#!/usr/bin/env python3
"""Drive exit confirmations with the Russian catalog in a real xterm PTY."""
import errno
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import termios
import time


def expect(master, marker):
    output = bytearray()
    deadline = time.monotonic() + 5
    while marker not in output:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([master], [], [], remaining)[0]:
            break
        try:
            data = os.read(master, 8192)
        except OSError as error:
            if error.errno != errno.EIO:
                raise
            break
        if not data:
            break
        output.extend(data)
    if marker not in output:
        raise AssertionError(f"Missing {marker!r} in {output[-500:]!r}")
    return output


def check(binary, label, response, save, split=False):
    print(label, flush=True)
    with tempfile.TemporaryDirectory() as tmp:
        target = Path(tmp) / "sample.txt"
        target.touch()
        env = dict(os.environ, TERM="xterm", LC_ALL="ru_RU.UTF-8", LANGUAGE="ru",
                   HOME=tmp, XDG_CONFIG_HOME=tmp, XDG_DATA_HOME=tmp,
                   MANO_NO_CAT_BACKGROUND="1")
        master, slave = pty.openpty()
        try:
            termios.tcsetwinsize(slave, (24, 96))
            proc = subprocess.Popen([binary, "-I", target.name], cwd=tmp, env=env,
                                    stdin=slave, stdout=slave, stderr=slave)
        finally:
            os.close(slave)
        try:
            # Mano shows the xterm cursor when it waits for more input.
            # Synchronize on that transition so two writes cannot become
            # a single read, even on a slow runner.
            ready = b"\033[?25h"
            expect(master, ready)
            os.write(master, b"x\x18")  # Modify, then Ctrl+X.
            prompt = expect(master, ready)
            if "Сохранить".encode() not in prompt:
                raise AssertionError(f"Expected Russian save prompt: {prompt!r}")
            if split:
                os.write(master, response[:1])
                expect(master, ready)
                response = response[1:]
            os.write(master, response)
            if save:
                expect(master, target.name.encode())
                os.write(master, b"\r")  # Accept the existing filename.
            if proc.wait(timeout=5) != 0:
                raise AssertionError(f"Unexpected exit status {proc.returncode}")
            expected = b"x\n" if save else b""
            if target.read_bytes() != expected:
                raise AssertionError(f"Expected {expected!r}, got {target.read_bytes()!r}")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            os.close(master)


if __name__ == "__main__":
    editor = Path(sys.argv[1]).resolve()
    check(editor, "Split Cyrillic Yes", "д".encode(), True, split=True)
    check(editor, "Split Cyrillic No", "н".encode(), False, split=True)
    check(editor, "Invalid continuation preserves No", b"\xd0n", False, split=True)
    check(editor, "Paste uses first character", "\033[200~дn\033[201~".encode(), True)
    check(editor, "Empty paste preserves next key", b"\033[200~\033[201~n", False)
