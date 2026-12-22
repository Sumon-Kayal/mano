#!/usr/bin/env python3
"""Drive the installed editors through a PTY and compare the saved bytes."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import pexpect


ORIGINAL = b"alpha\nbeta\n"
SAVE = (b"\x13", b"Wrote")
EXIT = (b"\x18", pexpect.EOF)


def session(binary, name, steps, expected=ORIGINAL, options=()):
    print(name, flush=True)
    with tempfile.TemporaryDirectory() as home:
        target = Path(home, "sample.txt")
        target.write_bytes(ORIGINAL)
        env = dict(os.environ, TERM="xterm", LC_ALL="C.UTF-8", LANGUAGE="C",
                   HOME=home, XDG_CONFIG_HOME=home, XDG_DATA_HOME=home,
                   MANO_NO_CAT_BACKGROUND="1")
        with pexpect.spawn(str(binary), ["-I", *options, target.name],
                           cwd=home, env=env, dimensions=(24, 96), timeout=10) as child:
            child.expect_exact(b"\x1b[?25h")  # Cursor visible, ready for input.
            for keys, marker in steps:
                child.send(keys)
                child.expect_exact(marker)
        if child.exitstatus != 0:
            raise AssertionError(f"{name} exited with {child.exitstatus}, signal {child.signalstatus}")
        actual = target.read_bytes()
        if actual != expected:
            raise AssertionError(f"{name} saved {actual!r}, expected {expected!r}")


def check_syntaxes(binary):
    with tempfile.TemporaryDirectory() as home:
        syntax_dir = binary.parents[1] / "share/mano"
        config = Path(home, "manorc")
        config.write_text(f'include "{syntax_dir}/*.manorc"\n', encoding="utf-8")
        names = subprocess.check_output(
            [binary, "--rcfile", config, "--listsyntaxes"], text=True,
            env=dict(os.environ, HOME=home, LC_ALL="C.UTF-8")).split()
        missing = {"c", "python", "sh", "yaml"} - set(names)
        if missing:
            raise AssertionError(f"Missing installed syntaxes {missing}")


if __name__ == "__main__":
    editor = Path(sys.argv[1]).resolve()
    check_syntaxes(editor)
    session(editor, "Go to line and insert UTF-8",
            [("é".encode(), b"Modified"), SAVE, EXIT],
            "alpha\nbéeta\n".encode(), ["+2,2"])
    session(editor, "Cut and paste a line",
            [(b"\x0b", b"Modified"), (b"\x0e\x15\x13", b"Wrote"), EXIT],
            b"beta\nalpha\n")
    session(editor, "Undo and redo",
            [(b"Z", b"Modified"), (b"\x1bu", b"Undid"), (b"\x1be", b"Modified"),
             SAVE, EXIT], b"Zalpha\nbeta\n")
    session(editor, "Search for the second line",
            [(b"\x06", b"Search:"), (b"beta\r!", b"Modified"), SAVE, EXIT],
            b"alpha\n!beta\n")
    session(editor, "Replace and confirm",
            [(b"\x1c", b"Search (to replace)"), (b"beta\r", b"Replace with"),
             (b"gamma\r", b"instance?"), (b"a", b"Replaced"), SAVE, EXIT],
            b"alpha\ngamma\n")
    session(editor, "Exit without saving",
            [(b"x\x18", b"Save modified buffer"), (b"n", pexpect.EOF)])
    session(editor, "Open and close help",
            [(b"\x07", b"Display this help text"), (b"\x18", b"sample.txt"), EXIT])
    session(editor, "View mode blocks changes",
            [(b"Z", b"invalid in view mode"), EXIT], options=["--view"])
    # Keep rmano's invocation name so it enables restricted mode.
    session(editor.with_name("rmano"), "Restricted mode blocks file insertion",
            [(b"\x12", b"disabled in restricted mode"), EXIT])
    print("Editor regression tests passed.")
