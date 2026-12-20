"""Signal checks. Use the same CPython as the installed voice directory."""
import os
from pathlib import Path
import sys
import unittest

SRC = Path(__file__).resolve().parents[1] / 'crates/octotype-desktop/src/audio'
sys.path.insert(0, str(SRC))
import engine

ROOT = os.environ.get('OCTOTYPE_TEST_VOICES')
if ROOT:
    sys.path.insert(0, str(Path(ROOT)/'en/lib'))

try:
    import numpy as np
except ImportError:
    np = None


@unittest.skipIf(np is None, 'Requires NumPy from the audio runtime')
class Playback(unittest.TestCase):
    def setUp(self):
        engine.np = np

    def test_tempo_keeps_pitch_and_source(self):
        rate = engine.SAMPLE_RATE
        t = np.arange(rate) / rate
        for hz in (120, 220):
            tone = (16000 * np.sin(2 * np.pi * hz * t)).astype(np.int16)
            for original in (50, 100, 200):
                clip = engine.Recording(tone.copy(), original, 0, ())
                for speed in (50, 75, 100, 150, 200):
                    output = clip.render(speed)
                    self.assertEqual(len(output), round(rate * original / speed))
                    spectrum = np.abs(np.fft.rfft(output, n=4*rate))
                    self.assertAlmostEqual(spectrum.argmax()/4, hz, delta=1)
                    np.testing.assert_array_equal(output, clip.render(speed))
                np.testing.assert_array_equal(clip.render(original), tone)

    def test_review_uses_original_for_every_clip(self):
        class Output:
            def play(self, clip, speed):
                self.pcm = clip.render(speed)

        pipeline = engine.Pipeline(lambda *args, **kwargs: None, None)
        pipeline.player = Output()
        pipeline.review = True
        pipeline.speed = 150
        for i, speed in enumerate((50, 75, 100, 150, 200)):
            samples = round(engine.SAMPLE_RATE * 100 / speed)
            tone = 12000 * np.sin(2*np.pi*180*np.arange(samples) / engine.SAMPLE_RATE)
            pipeline.errors[i] = engine.Recording(tone.astype(np.int16), speed, 0, ())
        for index in pipeline.errors:
            pipeline.play(index)
            audio = pipeline.player.pcm
            self.assertEqual(len(audio), 16000)
            self.assertEqual(np.abs(np.fft.rfft(audio, engine.SAMPLE_RATE)).argmax(), 180)
            pipeline.play(index, replay=True)
            np.testing.assert_array_equal(pipeline.player.pcm, audio)

    def test_zero_frame_boundaries_and_suspension(self):
        import io
        import json
        samples = np.ones(30 * engine.HOP, dtype=np.float32)
        cuts = engine.word_cuts(samples, ('a', ',', 'b', ',', 'c'), (10, 0, 10, 0, 10))
        self.assertEqual(len(cuts), 2)
        pcm = (samples * 16000).astype(np.int16)
        original = engine.Recording(pcm, 100, 1, cuts)
        header = [4, True, 0, True, [[True, 0, 100, 1, len(pcm), cuts]]]
        state = io.BytesIO(json.dumps(header).encode()+b'\n'+pcm.tobytes())
        pipeline = engine.Pipeline(None, None)
        engine.restore(pipeline, state)
        for rate in (50, 100, 200):
            out = pipeline.errors[0].render(rate)
            np.testing.assert_array_equal(out, original.render(rate))
            for i, cut in enumerate(cuts):
                start = round(cut*100/rate) + i*engine.WORD_GAP
                self.assertFalse(out[start:start+engine.WORD_GAP].any())


@unittest.skipUnless(ROOT, 'Provide a private voice directory')
class Models(unittest.TestCase):
    def test_dictation(self):
        for lang, phrases in [('ru', ['добро тест дорога', 'с тобой в мае', 'я и ты']),
                              ('en', ['hello world again', 'do my best', 'a and I'])]:
            voice = engine.VOICES[lang](Path(ROOT)/lang)
            for text in phrases:
                for speaker, speed in [(0, 100), (1, 150)]:
                    clip = voice.say(text, speaker, speed)
                    self.assertEqual(len(clip.cuts), len(text.split())-1, text)
                    audio = clip.render(speed)
                    for i, cut in enumerate(clip.cuts):
                        pos = cut + i * engine.WORD_GAP
                        self.assertFalse(audio[pos:pos+engine.WORD_GAP].any())
                    for _ in range(3):
                        np.testing.assert_array_equal(audio, clip.render(speed))


if __name__ == '__main__':
    unittest.main()
