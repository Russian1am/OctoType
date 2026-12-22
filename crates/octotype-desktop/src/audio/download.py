"""Private, resumable store. Package URLs, lengths and hashes ship in the binary."""
import hashlib
import http.client
import json
import os
import platform
import shutil
import sys
import subprocess
import tarfile
import threading
import time
import urllib.error
import urllib.request
import zipfile
from pathlib import Path


class Interrupted(Exception):
    pass


def verify(path, spec):
    if not path.is_file() or path.is_symlink() or path.stat().st_size != spec[1]:
        return False
    digest = hashlib.sha256()
    with path.open('rb') as f:
        for chunk in iter(lambda: f.read(131072), b''):
            digest.update(chunk)
    return digest.hexdigest() == spec[2]


def packages(manifest, language):
    version = 'cp%d%d' % sys.version_info[:2]
    machine = platform.machine()
    wheels = {k: v for k, v in manifest['wheels'].items()
              if f'-{version}-{version}-' in k and k.endswith(f'_{machine}.whl')}
    if sys.platform != 'linux' or machine not in ('x86_64', 'aarch64'):
        raise ValueError(f'Unsupported platform: {sys.platform} {machine}. Use Linux x86_64 or aarch64.')
    if (len(wheels) != 2 or sys.implementation.name != 'cpython'
            or 't' in getattr(sys, 'abiflags', '')):
        raise ValueError(f'Found {platform.python_implementation()} {platform.python_version()} · '
                         'install standard CPython 3.11–3.14 for Audio')
    if language == 'en':
        wheels['dizione.zip'] = manifest['wheels']['dizione.zip']
    else:
        if sys.version_info < (3, 11):
            raise ValueError('Russian voice requires Python 3.11–3.14')
        wheels.update((k, v) for k, v in manifest['wheels'].items() if k.startswith('tiny_voca_ru-'))
    return wheels


class Transfer:
    def __init__(self, emit, stop):
        self.emit, self.stop = emit, stop
        self.last = self.start = time.monotonic()
        self.network = self.base = self.total = 0

    def check(self):
        if self.stop.is_set():
            raise Interrupted()

    def status(self, state, offset=0):
        self.last = time.monotonic()
        self.emit('download', state=state, done=self.base + offset, total=self.total,
                  rate=int(self.network / max(.1, self.last - self.start)))

    def fetch(self, path, spec):
        url, size, _ = spec
        path.parent.mkdir(parents=True, exist_ok=True)
        delay = 1
        if path.exists() and path.stat().st_size >= size and not verify(path, spec):
            path.unlink()
            self.status('File changed · restarting this file')
        while True:
            self.check()
            offset = path.stat().st_size if path.exists() else 0
            if offset == size:
                self.status('Verifying', offset)
                if not verify(path, spec):
                    path.unlink()
                    raise ValueError('Checksum mismatch · retry download')
                self.base += size
                return
            headers = {'Accept-Encoding': 'identity'}
            if offset:
                headers['Range'] = f'bytes={offset}-'
            try:
                request = urllib.request.Request(url, headers=headers)
                with urllib.request.urlopen(request, timeout=10) as response:
                    if response.status == 206:
                        if response.headers.get('Content-Range') != f'bytes {offset}-{size-1}/{size}':
                            raise ValueError('Server returned an invalid byte range')
                    elif response.status == 200:
                        if offset:
                            self.status('Server cannot resume · restarting this file')
                        offset = 0
                    else:
                        raise ValueError(f'Unexpected HTTP {response.status}')
                    length = response.headers.get('Content-Length')
                    if length and int(length) != size - offset:
                        raise ValueError('Remote file changed · update OctoType')
                    self.check()
                    with path.open('ab' if offset else 'wb') as out:
                        while offset < size:
                            self.check()
                            data = response.read1(min(65536, size-offset))
                            if not data:
                                raise ConnectionError('Incomplete file')
                            out.write(data)
                            self.network += len(data)
                            offset += len(data)
                            if self.network and time.monotonic() - self.last > .12:
                                self.status('Downloading', offset)
                        out.flush()
                        os.fsync(out.fileno())
                continue
            except urllib.error.HTTPError as error:
                if error.code == 404 and '/resolve/main/onnx/' in url:
                    url = url.replace('/resolve/main/onnx/', '/resolve/main/')
                    continue
                if error.code == 416 and offset:
                    path.unlink()
                    self.status('Range refused · restarting this file')
                    continue
                if error.code not in (408, 429, 500, 502, 503, 504):
                    raise
            except (urllib.error.URLError, TimeoutError, ConnectionError, http.client.HTTPException):
                pass
            self.status('Waiting for connection', path.stat().st_size if path.exists() else 0)
            if self.stop.wait(delay):
                raise Interrupted()
            delay = min(60, delay * 2)


def wheel_hashes(archive):
    """Read PEP 427 digests only from the already verified wheel, never from lib/."""
    import csv
    records = [name for name in archive.namelist() if name.endswith('.dist-info/RECORD')]
    if len(records) != 1:
        return {}
    result = {}
    for name, digest, size in csv.reader(archive.read(records[0]).decode('utf-8').splitlines()):
        if digest.startswith('sha256=') and name != records[0]:
            result[name] = digest[7:]
    return result


def matches_member(archive, name, installed, expected):
    # The pinned wheel authenticates RECORD. Avoid inflating large shared
    # objects again. Compare unhashed files (including RECORD itself) directly.
    if expected:
        import base64
        digest = hashlib.file_digest(installed, 'sha256').digest()
        return base64.urlsafe_b64encode(digest).rstrip(b'=').decode('ascii') == expected
    with archive.open(name) as original:
        while chunk := original.read(131072):
            if installed.read(len(chunk)) != chunk:
                return False
    return not installed.read(1)


class Store:
    def __init__(self, root, manifest, language):
        self.language = language
        self.root = root
        self.live = root / language
        self.partial = root / (language + '.partial')
        self.specs = manifest.get(language)
        self.wheels = packages(manifest, language)

    def state(self):
        if self.live.is_dir():
            return 'Installed'
        if self.partial.is_dir():
            return 'Paused'
        return 'Not installed'

    def remove(self, partial_only=False):
        for path in ([self.partial] if partial_only else [self.live, self.partial]):
            if path.exists():
                shutil.rmtree(path)

    def import_archive(self, archive, transfer):
        # Accept both the original directory layout and flat voice archives.
        # Never use an archive member name as the output path.
        with zipfile.ZipFile(archive) as z:
            for name, spec in self.specs.items():
                transfer.check()
                dest = self.partial / name
                if verify(dest, spec):
                    continue
                candidates = [i for i in z.infolist() if Path(i.filename).name == dest.name
                              and i.file_size == spec[1]]
                if len(candidates) != 1:
                    raise ValueError(f'Wrong voice archive or missing file: {dest.name}')
                dest.parent.mkdir(parents=True, exist_ok=True)
                with z.open(candidates[0]) as src, dest.open('wb') as out:
                    while data := src.read(65536):
                        transfer.check()
                        out.write(data)
                if not verify(dest, spec):
                    dest.unlink()
                    raise ValueError(f'Archive checksum mismatch: {dest.name}')

    def install(self, emit, stop, probe, archive=None):
        if not self.specs:
            raise ValueError('Missing verified voice manifest')
        t = Transfer(emit, stop)
        files = {**self.wheels, **self.specs}
        t.total = sum(spec[1] for spec in files.values())
        t.status('Preparing')
        self.partial.mkdir(parents=True, exist_ok=True)
        missing = sum(max(0, spec[1] - ((self.partial / k).stat().st_size
                      if (self.partial / k).is_file() else 0)) for k, spec in files.items())
        if shutil.disk_usage(self.partial).free < missing + 160 * 1024**2:
            raise OSError('Not enough disk space · free at least 225 MB')
        if archive:
            t.status('Importing ZIP')
            self.import_archive(archive, t)
        for k, spec in files.items():
            t.fetch(self.partial / k, spec)
        t.check()
        t.status('Installing')
        self.unpack(self.partial, stop)
        t.check()
        probe(self.partial)
        t.check()
        self.partial.rename(self.live)

    def unpack(self, folder, stop, checking=False):
        libs = folder / 'lib'
        expected = set()
        if libs.exists() and not checking:
            shutil.rmtree(libs)
        for k in self.wheels:
            with zipfile.ZipFile(folder / k) as z:
                hashes = wheel_hashes(z) if checking and k.endswith('.whl') else {}
                for name in z.namelist():
                    if stop.is_set():
                        raise Interrupted()
                    if name.endswith('/') or '..' in Path(name).parts or name.startswith('/'):
                        continue
                    if k == 'dizione.zip':
                        if '/src/dizione/' not in name:
                            continue
                        rel = name.split('/src/', 1)[1]
                    else:
                        rel = name
                    out = libs / rel
                    if checking:
                        expected.add(out)
                        if out.is_symlink() or not out.is_file():
                            raise ValueError('Missing runtime file · remove and reinstall')
                        with out.open('rb') as installed:
                            if (os.fstat(installed.fileno()).st_size != z.getinfo(name).file_size
                                    or not matches_member(z, name, installed, hashes.get(name))):
                                raise ValueError('Damaged runtime · remove and reinstall')
                        continue
                    out.parent.mkdir(parents=True, exist_ok=True)
                    with z.open(name) as src, out.open('wb') as dest:
                        shutil.copyfileobj(src, dest)

        if checking and (libs.is_symlink() or any(
                f.is_symlink() or (f.is_file() and f not in expected) for f in libs.rglob('*'))):
            raise ValueError('Unexpected runtime files · remove and reinstall')

    def validate(self):
        for name, spec in {**self.specs, **self.wheels}.items():
            if not verify(self.live / name, spec):
                raise ValueError('Damaged installation · remove and download again')
        self.unpack(self.live, threading.Event(), checking=True)


def interpreter_version(executable):
    """Check a candidate before exec, including version aliases and free-threaded builds."""
    probe = ("import sys,ctypes,ssl; "
             "print(sys.version_info.minor if sys.implementation.name == 'cpython' "
             "and sys.version_info.major == 3 and 't' not in sys.abiflags else 0)")
    try:
        result = subprocess.run([executable, '-ISB', '-c', probe], capture_output=True,
                                timeout=4, check=True)
        return int(result.stdout)
    except (OSError, ValueError, subprocess.SubprocessError):
        return 0


def select_store(root, manifest, language):
    """Stay offline on startup. Reuse an existing matching ABI if available."""
    try:
        current = Store(root, manifest, language)
    except ValueError:
        if (sys.platform != 'linux' or platform.machine() not in manifest['python']
                or not hasattr(sys, 'orig_argv')):
            raise
        current = None
    installed = root / language
    versions = range(14, 9 if language == 'en' else 10, -1)
    preferred = next((v for v in versions if any(installed.glob(f'numpy-*-cp3{v}-cp3{v}-*.whl'))), None)
    if current and (preferred is None or preferred == sys.version_info.minor):
        return current

    candidates = [PythonInstall.executable(root)]
    candidates.extend(shutil.which(f'python3.{v}') for v in versions)
    fallback = None
    for path in candidates:
        if not path or not os.access(path, os.X_OK):
            continue
        version = interpreter_version(path)
        if version not in versions:
            continue
        if preferred is None or preferred == version:
            os.execv(path, [str(path), *sys.orig_argv[1:]])
        fallback = fallback or path
    if current:
        return current
    if fallback:
        os.execv(fallback, [str(fallback), *sys.orig_argv[1:]])
    return PythonInstall(root, manifest)


class PythonInstall:
    """Optional shared interpreter. Never writes to the system Python or PATH."""
    def __init__(self, root, manifest):
        self.live = self.executable(root).parents[2]
        self.partial = root / (self.live.name + '.partial')
        self.wheels = {}
        self.specs = {'python.tar.gz': manifest['python'][platform.machine()]}

    @staticmethod
    def executable(root):
        return root / 'cpython-3.14.10/python/bin/python3.14'

    def state(self):
        return 'Paused' if self.partial.is_dir() else 'Not installed'

    def remove(self, partial_only=False):
        if self.partial.is_dir():
            shutil.rmtree(self.partial)

    def install(self, emit, stop):
        if not hasattr(tarfile, 'data_filter'):
            raise ValueError('Install python3.14 and restart OctoType')
        self.partial.mkdir(parents=True, exist_ok=True)
        if shutil.disk_usage(self.partial).free < 180 * 1024**2:
            raise OSError('Free at least 180 MB for the Audio interpreter')
        transfer = Transfer(emit, stop)
        spec = self.specs['python.tar.gz']
        transfer.total = spec[1]
        archive = self.partial / 'python.tar.gz'
        transfer.fetch(archive, spec)
        transfer.status('Installing Python')
        folder = self.partial / 'python'
        if folder.exists():
            shutil.rmtree(folder)
        with tarfile.open(archive, 'r:gz') as tar:
            for member in tar:
                transfer.check()
                tar.extract(member, self.partial, filter='data')
        if interpreter_version(folder / 'bin/python3.14') != 14:
            raise ValueError('Python setup failed · install python3.14 and restart')
        transfer.check()
        archive.unlink()
        self.partial.rename(self.live)
        return self.executable(self.live.parent)
