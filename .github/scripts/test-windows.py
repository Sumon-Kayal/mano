#!/usr/bin/env python3
"""Exercise the unzipped editor on Windows without any MSYS2 tools on PATH."""
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import time

from winpty import Backend, PtyProcess


def expect(child, marker):
    deadline = time.monotonic() + 15
    output = ""
    while marker not in output:
        left = deadline - time.monotonic()
        if left <= 0 or not select.select([child], [], [], left)[0]:
            raise TimeoutError(f"Waiting for {marker!r}, got {output[-1000:]!r}")
        try:
            output += child.read()
        except EOFError as exc:
            raise AssertionError(f"Editor closed early: {output[-1000:]!r}") from exc


def check(root, work):
    binaries = root / "usr/bin"
    mano = str(binaries / "mano.exe")
    env = {k: os.environ[k] for k in ("SYSTEMROOT", "USERPROFILE", "TEMP", "TMP")}
    env.update(PATH=os.path.join(env["SYSTEMROOT"], "System32"), HOME=work, LC_ALL="C.UTF-8")

    def run(binary, option):
        return subprocess.check_output([binary, option], cwd=work, env=env,
                                       text=True, encoding="utf-8", timeout=15)

    version = run(mano, "--version")
    print(version, flush=True)
    if "Mano, version" not in version or "--enable-utf8" not in version:
        raise AssertionError("Unexpected Mano build")
    if "--version" not in run(binaries / "rmano.exe", "--help"):
        raise AssertionError("The restricted editor did not start")
    syntaxes = run(mano, "--listsyntaxes").split()
    if not {"python", "c", "yaml"} <= set(syntaxes):
        raise AssertionError(f"Bundled syntax definitions unavailable: {syntaxes}")

    # Use the console's default TERM and the ZIP's own terminfo database.
    target = Path(work, "notes.txt")
    target.write_bytes(b"second\n")
    child = PtyProcess.spawn([mano, target.name], cwd=work, env=env, backend=Backend.ConPTY)
    try:
        expect(child, target.name)
        child.write("first ")
        expect(child, "Modified")
        child.write("\x13")  # Ctrl+S
        expect(child, "Wrote")
        child.write("\x18")  # Ctrl+X
        child.wait()
        if child.exitstatus != 0 or target.read_bytes() != b"first second\n":
            raise AssertionError("Windows edit/save/exit failed")
    finally:
        child.close(force=True)
    print("Windows console edit, save and exit passed.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(sys.argv[1]).resolve(), directory)
