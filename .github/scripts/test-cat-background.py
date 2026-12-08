#!/usr/bin/env python3
"""Exercise the portrait in a real pseudo-terminal, with a virtual screen."""
import errno
import fcntl
import os
from pathlib import Path
import pty
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

import pyte

binary = str(Path(sys.argv[1]).resolve())


def session(disabled=False):
    with tempfile.TemporaryDirectory() as tmp:
        target = Path(tmp) / "sample.txt"
        target.touch()
        master, slave = pty.openpty()
        screen = pyte.Screen(80, 30)
        stream = pyte.ByteStream(screen)

        def resize(rows, cols):
            fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            screen.resize(lines=rows, columns=cols)

        resize(30, 80)
        env = dict(os.environ, TERM="xterm", LC_ALL="C", HOME=tmp,
                   XDG_CONFIG_HOME=tmp, XDG_DATA_HOME=tmp)
        env.pop("MANO_NO_CAT_BACKGROUND", None)
        if disabled:
            env["MANO_NO_CAT_BACKGROUND"] = "1"
        proc = subprocess.Popen([binary, "-I", str(target)], stdin=slave,
                                stdout=slave, stderr=slave, env=env)
        os.close(slave)

        def pump(seconds):
            deadline = time.monotonic() + seconds
            while time.monotonic() < deadline:
                if not select.select([master], [], [], max(0, deadline-time.monotonic()))[0]:
                    break
                try:
                    chunk = os.read(master, 65536)
                except OSError as error:
                    if error.errno == errno.EIO:
                        break
                    raise
                if not chunk:
                    break
                stream.feed(chunk)

        def art_visible():
            middle = "".join(screen.display[2:-3])
            return middle.count("%") + middle.count("#") >= 12

        def expect(predicate, label):
            deadline = time.monotonic() + 8
            while time.monotonic() < deadline:
                pump(0.15)
                if predicate():
                    return
            raise AssertionError(label + "\n" + "\n".join(screen.display))

        try:
            expect(lambda: "sample.txt" in screen.display[0], "Editor did not start")
            if disabled:
                pump(0.5)
                assert not art_visible(), "Portrait appeared despite opt-out"
            else:
                expect(art_visible, "Portrait missing on empty buffer")
                resize(10, 40)
                proc.send_signal(signal.SIGWINCH)
                expect(lambda: not art_visible(), "Portrait remained in small terminal")
                resize(30, 80)
                proc.send_signal(signal.SIGWINCH)
                expect(art_visible, "Portrait failed to return after resizing")
            os.write(master, b"x")
            expect(lambda: "x" in screen.display[1] and not art_visible(),
                   "Typing did not clear portrait")
            os.write(master, b"\x13")  # Ctrl+S: save current buffer
            expect(lambda: target.read_bytes() in (b"x", b"x\n"),
                   "Saved content differs from typed text")
            os.write(master, b"\x18")  # Ctrl+X: exit
            proc.wait(timeout=8)
            assert proc.returncode == 0
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            os.close(master)


session()
session(disabled=True)
print("Portrait terminal regression tests passed.")
