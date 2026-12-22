"""One local voice per worker. No network operations during inference."""
import ctypes as ct
import urllib.error
import json
import os
import sys
import time
import threading
from pathlib import Path
from typing import NamedTuple

if "Store" not in globals():
    from download import Interrupted, Store, PythonInstall, select_store
import queue
from concurrent.futures import ThreadPoolExecutor


SAMPLE_RATE = 24000
HOP = 256  # samples per duration frame in both pinned ONNX models
WORD_GAP = SAMPLE_RATE * 160 // 1000


def stretch(pcm, ratio):
    """WSOLA: change tempo by overlapping phase-matched windows at the original rate."""
    if ratio == 1 or not len(pcm):
        return pcm
    target = max(1, round(len(pcm) / ratio))
    # 15 ms overlap, searching up to 10 ms either side of the ideal position.
    hop = min(SAMPLE_RATE * 15 // 1000, len(pcm) // 2, target // 2)
    if not hop:
        return np.resize(pcm, target)
    search = min(hop, SAMPLE_RATE // 100)
    src = pcm.astype(np.float32)
    result = np.empty(target, np.float32)
    result[:2*hop] = src[:2*hop]
    fade = np.linspace(0, 1, hop, dtype=np.float32)
    for pos in range(hop, target-hop, hop):
        length = min(2*hop, target-pos)
        center = min(round(pos * ratio), len(src)-length)
        lo = max(0, center-search)
        hi = min(len(src)-length, center+search)
        previous = result[pos:pos+hop]
        # Normalized correlation prevents matching a louder, unrelated syllable.
        section = src[lo:hi+hop]
        energy = np.cumsum(np.r_[0., section * section], dtype=np.float64)
        scores = np.correlate(section, previous) / np.sqrt(1 + energy[hop:] - energy[:-hop])
        start = lo + int(scores.argmax()) if scores.max() > 0 else center
        block = src[start:start+length]
        previous += (block[:hop] - previous) * fade
        result[pos+hop:pos+length] = block[hop:]
    return result.astype(np.int16)


class Recording(NamedTuple):
    pcm: object
    speed: int
    speaker: int
    cuts: tuple

    def render(self, speed):
        # Always begin with the original samples, including on repeated reviews.
        # Stretch speech only, keeping the silent intervals at a fixed duration.
        if speed == self.speed and not self.cuts:
            # Player.pump copies into a floating point buffer before applying gain.
            return self.pcm
        ratio = speed / self.speed
        silence = np.zeros(WORD_GAP, np.int16)
        parts = []
        start = 0
        for end in (*self.cuts, len(self.pcm)):
            word = stretch(self.pcm[start:end], ratio)
            if parts:
                parts.append(silence)
            parts.append(word)
            start = end
        return np.concatenate(parts)


def word_cuts(samples, symbols, durations):
    """Use the model's alignment, even when it predicts a zero-frame pause."""
    cuts = []
    offset = 0
    for symbol, frames in zip(symbols, durations, strict=True):
        size = int(frames) * HOP
        if symbol == ',':
            # Choose a quiet 3 ms interval near the predicted boundary. Keep
            # all samples, fading on either side of the split to avoid clicks.
            center = offset + size // 2
            radius = SAMPLE_RATE // 100
            width = SAMPLE_RATE * 3 // 1000
            lo = max(center-radius, (cuts[-1] if cuts else 0)+width)
            hi = min(center+radius, len(samples)-width)
            if lo > hi:
                raise ValueError('Invalid word alignment')
            area = samples[lo-width:hi+width]
            energy = np.cumsum(np.r_[0., area * area], dtype=np.float64)
            cut = lo + int(np.argmin(energy[2*width:] - energy[:-2*width]))
            fade = np.linspace(1., 0., width, dtype=np.float32)
            samples[cut-width:cut] *= fade
            samples[cut:cut+width] *= fade[::-1]
            cuts.append(cut)
        offset += size
    return tuple(cuts)


class Voice:
    def __init__(self, path):
        global np
        sys.path.insert(0, str(path / 'lib'))
        import numpy as np
        import onnxruntime as ort
        self.frontend = self.prepare(path)
        options = ort.SessionOptions()
        options.intra_op_num_threads = 2
        options.inter_op_num_threads = 1
        options.enable_cpu_mem_arena = False
        options.add_session_config_entry('session.intra_op.allow_spinning', '0')
        self.session = ort.InferenceSession(str(path / 'onnx/model.onnx'),
            sess_options=options, providers=['CPUExecutionProvider'])
        self.say(self.probe, 0, 100)

    def say(self, text, voice, speed):
        # Commas are speech-only markers. Plain spaces can disappear entirely
        # in the Russian frontend, notably after single-letter prepositions.
        words = text.split()
        phones = self.frontend(', '.join(words) + '.')
        inputs = dict(tokens=np.array([phones.ids], np.int64),
                      stress=np.array([phones.stress], np.int64),
                      voice=np.array([voice], np.int64), speed=np.array([speed/100], np.float32),
                      pitch_shift=np.zeros(1, np.float32), pitch_range=np.ones(1, np.float32))
        samples, durations = self.session.run(['audio', 'durations'], inputs)
        samples = samples.ravel()
        if not (500 < len(samples) <= 768000) or not np.isfinite(samples).all():
            raise ValueError('Invalid audio from voice')
        peak = np.max(np.abs(samples))
        if peak < 0.0001:
            raise ValueError('Silent recording')
        cuts = word_cuts(samples, phones.symbols, durations.ravel())
        pcm = (samples * min(32767, 32000/peak)).astype(np.int16)
        return Recording(pcm, speed, voice, cuts)


class English(Voice):
    probe = 'Ready'

    @staticmethod
    def prepare(path):
        os.environ['DIZIONE_DATA'] = str(path / 'phonemizer')
        import dizione
        return dizione.phonemize


class Russian(Voice):
    probe = 'старый замок'

    @staticmethod
    def prepare(path):
        from tiny_voca_ru.frontend import phonemize, SYMBOLS
        from tiny_voca_ru.frontend.stress import FullStress
        meta = json.loads((path / 'onnx/model.json').read_text(encoding='utf-8'))
        if list(SYMBOLS) != meta['symbols'] or meta['sample_rate'] != 24000 or meta['voices'] != ['F','M']:
            raise ValueError('Incompatible Russian voice')
        stress = FullStress(model_path=path / 'onnx/omograph.onnx', local_files_only=True)
        return lambda text: phonemize(text, stress=stress)


VOICES = {'en': English, 'ru': Russian}
IDLE_SECONDS = 300


class Spec(ct.Structure):
    _fields_ = [('freq',ct.c_int), ('format',ct.c_uint16), ('channels',ct.c_uint8),
                ('silence',ct.c_uint8), ('samples',ct.c_uint16), ('padding',ct.c_uint16),
                ('size',ct.c_uint32), ('callback',ct.c_void_p), ('userdata',ct.c_void_p)]


class Player:
    """Small queued SDL buffers allow live gain without regenerating speech."""
    def __init__(self):
        self.dev = 0
        self.gain = self.volume = 1.
        self.clip = None
        self.paused = False
        self.level = 0.

    def open(self):
        if self.dev:
            return
        self.sdl = s = ct.CDLL('libSDL2-2.0.so.0')
        s.SDL_GetError.restype = ct.c_char_p
        s.SDL_QueueAudio.argtypes = [ct.c_uint32, ct.c_void_p, ct.c_uint32]
        spec = Spec(SAMPLE_RATE, 0x8010, 1, 0, 512)
        if s.SDL_InitSubSystem(16) == 0:
            self.dev = s.SDL_OpenAudioDevice(None, 0, ct.byref(spec), None, 0)
        if not self.dev:
            raise OSError('Audio output unavailable · ' + s.SDL_GetError().decode(errors='replace'))

    def stop(self):
        if self.dev:
            self.sdl.SDL_ClearQueuedAudio(self.dev)
        self.clip = None
        self.level = 0.

    def play(self, recording, speed):
        self.open()
        self.stop()
        self.clip = recording.render(speed)
        self.pos = 0
        self.sdl.SDL_PauseAudioDevice(self.dev, int(self.paused))
        self.pump()

    def pump(self):
        if self.clip is None or self.paused:
            return
        if self.sdl.SDL_GetAudioDeviceStatus(self.dev) == 0:
            self.close()
            raise OSError('Audio device disconnected')
        queued = self.sdl.SDL_GetQueuedAudioSize(self.dev)
        if self.pos >= len(self.clip) and not queued:
            self.stop()
            return
        while queued < 1920 and self.pos < len(self.clip):
            x = self.clip[self.pos:self.pos+480].astype(np.float32)
            if self.gain == self.volume:
                x *= np.float32(self.volume / 32768)
            else:
                x *= np.linspace(self.gain, self.volume, len(x), dtype=np.float32) / 32768
                self.gain = self.volume
            self.level = min(1., float(np.sqrt(np.mean(x*x))) * 6.)
            # Smooth soft knee above -2 dB. Full-scale output remains bounded.
            hot = np.abs(x) > .8
            if hot.any():
                peaks = x[hot]
                x[hot] = np.sign(peaks) * (.8 + .199 * np.tanh((np.abs(peaks)-.8)/.199))
            data = (x*32767).astype('<i2')
            if self.sdl.SDL_QueueAudio(self.dev, data.ctypes.data, data.nbytes):
                self.close()
                raise OSError('Could not queue audio')
            queued += data.nbytes
            self.pos += len(data)

    def close(self):
        self.stop()
        if self.dev:
            self.sdl.SDL_CloseAudioDevice(self.dev)
            self.dev = 0
            self.sdl.SDL_QuitSubSystem(16)


class Pipeline:
    """Only this event loop mutates buffers. One outstanding synthesis at most."""
    def __init__(self, emit, executor, wake=None):
        self.wake = wake
        self.emit, self.executor = emit, executor
        self.voice = None
        self.player = Player()
        self.future = None
        self.serial = 0
        self.reset()

    def reset(self):
        self.player.stop()
        self.serial += 1
        self.round = 0
        self.version = 0
        self.current = None
        self.plan = []
        self.ready = {}
        self.errors = {}
        self.review = False
        self.started = False
        self.failed = False
        self.suspended = False
        self.last = 0.

    def configure(self, msg):
        new = msg['round'] != self.round
        if new:
            if msg.get('review'):
                self.player.stop()
                self.ready.clear()
                self.current = None
                self.review = True
                self.serial += 1
                self.started = False
            else:
                self.reset()
            self.round = msg['round']
        if 'completed' in msg:
            done = msg['completed']
            if done != self.current:
                raise ValueError('Out of order fragment')
            self.player.stop()
            self.last = 0.
            if msg['mistake']:
                if not self.review:
                    self.errors[done] = self.ready[done]
            else:
                self.errors.pop(done, None)
            self.ready.pop(done, None)
            self.current = None
        if self.version != msg['version']:
            self.version = msg['version']
            self.serial += 1
            self.ready = {i:x for i,x in self.ready.items() if i == self.current}
        self.speaker, self.speed = msg['voice'], msg['speed']
        self.plan = msg['plan'][:3]
        if len({i for i,_ in self.plan}) != len(self.plan):
            raise ValueError('Duplicate fragment')
        ids = {i for i,_ in self.plan}
        if self.current is not None and (not self.plan or self.current != self.plan[0][0]):
            raise ValueError('Current fragment must be completed first')
        self.ready = {i:x for i,x in self.ready.items() if i in ids}
        self.failed = False
        if not self.plan:
            self.emit('finished', count=len(self.errors), cache=self.memory())
        self.tick()

    def memory(self):
        return sum(x.pcm.nbytes for group in (self.ready, self.errors) for x in group.values())

    def play(self, index, replay=False):
        cached = self.errors if self.review else self.ready
        clip = cached[index]
        self.player.play(clip, self.speed if self.review else clip.speed)
        self.current = index
        self.started = True
        self.emit('playing', index=index, round=self.round, replay=replay,
                  cache=self.memory(), speaker=clip.speaker, rate=clip.speed)

    def tick(self):
        if self.future and self.future.done():
            result, self.future = self.future, None
            if self.request == self.serial and any(i == self.index for i,_ in self.plan):
                self.ready[self.index] = result.result()
                self.emit('generated', index=self.index, round=self.round, version=self.version,
                          ms=int((time.monotonic()-self.begin)*1000), cache=self.memory())
        if self.failed or self.suspended or not self.plan:
            return
        self.player.pump()
        if self.current is None:
            preload = 1 if self.started or self.review else 2
            if self.review or all(i in self.ready for i,_ in self.plan[:preload]):
                self.play(self.plan[0][0])
        if not self.future and not self.review:
            for i, text in self.plan[:3 if self.started else 2]:
                if i not in self.ready:
                    self.index, self.request = i, self.serial
                    self.begin = time.monotonic()
                    self.future = self.executor.submit(self.voice.say, text, self.speaker, self.speed)
                    if self.wake:
                        self.future.add_done_callback(self.wake)
                    self.emit('generating', index=i, round=self.round, version=self.version)
                    break
        now = time.monotonic()
        if now-self.last > .035 and (self.player.clip is not None or self.last):
            active = self.player.clip is not None and not self.player.paused
            self.emit('level', level=self.player.level if active else 0., active=active, round=self.round)
            self.last = now if active else 0.


def unload(pipe):
    """Replace the Python runtime, retaining only non-regenerable recordings.

    In particular, ORT arenas and the phonemizer's global dictionaries can
    outlive a session object. Linux keeps this anonymous descriptor across
    exec, and closes it automatically if the parent exits.
    """
    pipe.player.close()
    with os.fdopen(os.memfd_create('octotype-clips'), 'wb') as f:
        os.set_inheritable(f.fileno(), True)
        clips = [(True, key, value) for key, value in pipe.errors.items()]
        if not pipe.review and pipe.current is not None:
            clips.append((False, pipe.current, pipe.ready[pipe.current]))
        entries = [(bad, key, clip.speed, clip.speaker, len(clip.pcm), clip.cuts)
                   for bad, key, clip in clips]
        meta = [pipe.round, pipe.review, pipe.current, pipe.started, entries]
        f.write(json.dumps(meta).encode() + b'\n')
        for _, _, clip in clips:
            f.write(clip.pcm.tobytes())
        f.seek(0)
        # Reuse the embedded worker and manifest, replacing any previous fd.
        args = sys.orig_argv[:sys.orig_argv.index('-c') + 5]
        os.execv(sys.executable, [sys.executable, *args[1:], str(f.fileno())])


def restore(pipe, f):
    pipe.round, pipe.review, pipe.current, pipe.started, entries = json.loads(f.readline())
    for bad, key, rate, voice, samples, cuts in entries:
        data = np.frombuffer(f.read(2*samples), dtype=np.int16, count=samples)
        cache = pipe.errors if bad else pipe.ready
        cache[key] = Recording(data, rate, voice, tuple(cuts))


def serve(root, manifest, language):
    events = queue.Queue()
    def read():
        try:
            for line in sys.stdin:
                events.put(json.loads(line))
        finally:
            events.put({'cmd':'quit'})

    def emit(event, **values):
        print(json.dumps(dict(event=event, **values)), flush=True)

    def progress(event, **values):
        events.put(dict(cmd='status', **values))

    root.mkdir(exist_ok=True, parents=True, mode=0o700)
    store = select_store(root, manifest, language)
    bootstrap = isinstance(store, PythonInstall)
    factory = VOICES[language]

    def state():
        files = {**store.wheels, **store.specs}
        total = sum(v[1] for v in files.values())
        saved = sum(min((store.partial / k).stat().st_size, spec[1])
                    for k, spec in files.items() if (store.partial / k).is_file())
        emit('state', state=store.state(), total=total, done=saved,
             python=sys.version.split()[0] if bootstrap else None)

    stop = threading.Event()
    pool = ThreadPoolExecutor(max_workers=1)
    def wake(_):
        events.put(None)  # Only the event loop may consume a completed future.

    pipe = Pipeline(emit, pool, wake)
    threading.Thread(target=read, daemon=True).start()
    job = None
    action = None
    last_use = time.monotonic()


    def load(install, archive):
        started = time.monotonic()
        if bootstrap:
            return store.install(progress, stop)
        if install:
            # Warm-up runs against the staging folder before publication.
            voices = []
            store.install(progress, stop, lambda path: voices.append(factory(path)), archive)
            voice = voices.pop()
            sys.path.insert(0, str(store.live / 'lib'))
            os.environ['DIZIONE_DATA'] = str(store.live / 'phonemizer')
        else:
            store.validate()
            voice = factory(store.live)
        return voice, int((time.monotonic()-started)*1000)

    snapshot = os.fdopen(int(sys.argv[4]), 'rb') if len(sys.argv) > 4 else None
    if snapshot:
        emit('unloaded')
    else:
        events.put({'cmd':'init'})
    while True:
        try:
            if job and job.done() and events.empty():
                done, job = job, None
                if not action:
                    if bootstrap:
                        executable = str(done.result())
                        os.execv(executable, [executable, *sys.orig_argv[1:]])
                    pipe.voice, latency = done.result()
                    last_use = time.monotonic()
                    if snapshot:
                        restore(pipe, snapshot)
                        snapshot.close()
                        snapshot = None
                    pipe.suspended = False
                    emit('ready', ms=latency)
                del done
            if action and not job and not pipe.future:
                op, action = action, None
                if op == 'suspend':
                    unload(pipe)
                if op == 'delete' or op == 'cancel' and not store.live.is_dir():
                    pipe.reset()
                    pipe.player.close()
                    pipe.voice = None
                    store.remove(op == 'cancel')
                if store.live.is_dir() and not pipe.voice:
                    events.put({'cmd':'init'})
                else:
                    state()
                if op == 'delete':
                    break
            try:
                # The SDL device needs short refills only while playing. Work
                # completion and commands wake us even when there is no timer.
                pumping = pipe.player.clip is not None and not pipe.player.paused
                timeout = .009 if (pumping or pipe.last) and not pipe.failed and not pipe.suspended else None
                if not pipe.plan and not pipe.future and not job and pipe.voice:
                    remaining = IDLE_SECONDS - (time.monotonic() - last_use)
                    if remaining <= 0:
                        unload(pipe)
                    if timeout is None:
                        timeout = remaining
                msg = events.get(timeout=timeout)
            except queue.Empty:
                msg = None
            if msg is None:
                pipe.tick()
                continue
            cmd = msg['cmd']
            last_use = time.monotonic()
            if cmd == 'quit':
                break
            if cmd == 'status':
                if not action:
                    emit('download', **msg)
            elif cmd in ('init', 'download') and not job:
                if pipe.voice:
                    emit('ready', ms=0)
                elif store.live.is_dir() or cmd == 'download':
                    stop.clear()
                    emit('state', state='Loading' if store.live.is_dir() else 'Preparing')
                    job = pool.submit(load, not store.live.is_dir(), msg.get('archive'))
                    job.add_done_callback(wake)
                else:
                    state()
            elif cmd == 'suspend':
                pipe.suspended = True
                pipe.player.close()
                action = cmd
                stop.set()
            elif cmd in ('pause','cancel') and pipe.voice:
                emit('ready', ms=0)
            elif cmd in ('pause','delete','cancel'):
                action = cmd
                stop.set()
                pipe.reset()
            elif cmd == 'reset':
                if snapshot:
                    snapshot.close()
                    snapshot = None
                pipe.reset()
                pipe.player.close()
            elif cmd == 'plan':
                pipe.configure(msg)
            elif cmd == 'retry':
                pipe.failed = False
                if pipe.current is not None:
                    pipe.play(pipe.current, True)
            elif cmd == 'replay' and pipe.current is not None:
                pipe.play(pipe.current, True)
            elif cmd == 'volume':
                pipe.player.volume = msg['value']/100
                if pipe.player.clip is None:
                    pipe.player.gain = pipe.player.volume
            elif cmd == 'focus':
                p = pipe.player
                p.paused = not msg['value']
                if p.dev:
                    p.sdl.SDL_PauseAudioDevice(p.dev, int(p.paused))
            pipe.tick()
        except Interrupted:
            state()
        except Exception as error:
            if action and not job:
                action = None
            pipe.failed = True
            pipe.player.stop()
            message = str(error)[:200]
            if isinstance(error, urllib.error.HTTPError):
                message = (f'Python download refused (HTTP {error.code}) · install python3.14 and restart'
                           if bootstrap else f'Download refused (HTTP {error.code}) · Retry or import the model ZIP')
            emit('error', text=message, installed=store.live.is_dir())
    stop.set()
    pipe.player.close()
    pool.shutdown(wait=False, cancel_futures=True)


if __name__ == '__main__':
    os.umask(0o077)
    os.environ['OPENBLAS_NUM_THREADS'] = '1'
    os.environ['OMP_NUM_THREADS'] = '1'
    try:
        serve(Path(sys.argv[1]), json.loads(sys.argv[2]), sys.argv[3])
    except Exception as error:
        print(json.dumps(dict(event='error', text=str(error)[:200])), flush=True)
