"""Offline regression tests for OctoType Audio downloads."""
import base64
import hashlib
import io
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] /
                       'crates/octotype-desktop/src/audio'))
from download import Interrupted, Store, Transfer


class Response(io.BytesIO):
    def __init__(self, data, content_range=None, stop=None):
        super().__init__(data)
        self.stop = stop
        self.status = 206 if content_range else 200
        self.headers = {'Content-Length': str(len(data)), 'Content-Range': content_range}

    def read1(self, size):
        if self.stop:
            self.stop.set()
        return super().read1(size)


class InstalledWheelTest(unittest.TestCase):
    def test_hashes_come_from_the_verified_archive(self):
        with tempfile.TemporaryDirectory() as folder:
            store = Store.__new__(Store)
            store.live = Path(folder)
            store.specs = {}
            wheel = store.live / 'test.whl'
            digest = base64.urlsafe_b64encode(hashlib.sha256(b'pass').digest()).rstrip(b'=')
            record = 'test.dist-info/RECORD'
            with zipfile.ZipFile(wheel, 'w') as archive:
                archive.writestr('test.py', b'pass')
                archive.writestr(record, f'test.py,sha256={digest.decode()},4\n{record},,\n')
            store.wheels = {wheel.name: ['', wheel.stat().st_size,
                                         hashlib.sha256(wheel.read_bytes()).hexdigest()]}
            store.unpack(store.live, threading.Event())
            store.validate()
            lib = store.live / 'lib'
            for name in ['test.py', record]:
                file = lib / name
                original = file.read_bytes()
                for bad in (b'x' * len(original), original[:-1], original + b'x'):
                    file.write_bytes(bad)
                    with self.assertRaisesRegex(ValueError, 'Damaged runtime'):
                        store.validate()
                file.write_bytes(original)
            (lib / 'extra.py').touch()
            with self.assertRaisesRegex(ValueError, 'Unexpected runtime'):
                store.validate()


class TransferTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / 'voice'
        self.data = bytes(range(251)) * 800
        self.spec = ['https://example.invalid/voice', len(self.data),
                     hashlib.sha256(self.data).hexdigest()]
        self.stop = threading.Event()

    def fetch(self, response):
        with patch('urllib.request.urlopen', return_value=response) as request:
            Transfer(lambda *args, **kwargs: None, self.stop).fetch(self.path, self.spec)
            return request.call_args.args[0].get_header('Range')

    def test_resume_after_pause(self):
        with self.assertRaises(Interrupted):
            self.fetch(Response(self.data, stop=self.stop))
        self.assertEqual(self.path.read_bytes(), self.data[:65536])
        self.stop.clear()
        size = len(self.data)
        header = self.fetch(Response(self.data[65536:], f'bytes 65536-{size-1}/{size}'))
        self.assertEqual(header, 'bytes=65536-')
        self.assertEqual(self.path.read_bytes(), self.data)

    def test_server_ignores_range(self):
        self.path.write_bytes(self.data[:19])
        self.assertEqual(self.fetch(Response(self.data)), 'bytes=19-')
        self.assertEqual(self.path.read_bytes(), self.data)

    def test_offline_retry_preserves_bytes(self):
        self.path.write_bytes(self.data[:19])
        status = []
        size = len(self.data)
        resume = Response(self.data[19:], f'bytes 19-{size-1}/{size}')
        with patch('urllib.request.urlopen', side_effect=[ConnectionError(), resume]), \
                patch.object(self.stop, 'wait', return_value=False) as waiting:
            transfer = Transfer(lambda event, **info: status.append(info), self.stop)
            transfer.fetch(self.path, self.spec)
        waiting.assert_called_once_with(1)
        self.assertEqual(status[0]['state'], 'Waiting for connection')
        self.assertEqual(status[0]['done'], 19)
        self.assertEqual(self.data, self.path.read_bytes())

    def test_manual_pause_does_not_contact_server(self):
        self.stop.set()
        with patch('urllib.request.urlopen') as request, self.assertRaises(Interrupted):
            Transfer(lambda *args, **kwargs: None, self.stop).fetch(self.path, self.spec)
        request.assert_not_called()

    def test_wrong_range_preserves_partial(self):
        self.path.write_bytes(self.data[:19])
        with self.assertRaisesRegex(ValueError, 'invalid byte range'):
            self.fetch(Response(self.data[19:], 'bytes 10-19/20'))
        self.assertEqual(self.path.read_bytes(), self.data[:19])

    def test_wrong_digest_is_discarded(self):
        with self.assertRaisesRegex(ValueError, 'Checksum mismatch'):
            self.fetch(Response(b'x' * len(self.data)))
        self.assertFalse(self.path.exists())


if __name__ == '__main__':
    unittest.main()
