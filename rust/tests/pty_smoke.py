#!/usr/bin/env python3
"""Exercise real terminal input and file writes without third-party Python modules."""
import errno
import fcntl
import os
from pathlib import Path
import pty
import select
import signal
import struct
import sys
import tempfile
import termios
import time

def run_editor(binary, args, actions, env=None, exit_code=0, ignore_rc=True, start_marker=b"Mano 9.3-rust", flow_control=None, nano_defaults=False):
    pid, fd = pty.fork()
    if pid == 0:
        os.environ["TERM"] = "xterm-256color"
        os.environ["MANO_NO_CAT_BACKGROUND"] = "1"
        if env:
            os.environ.update(env)
        fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
        os.execv(binary, [binary, *(["-I"] if ignore_rc else []), *([] if nano_defaults else ["-L", "-Z"]), *args])
    data = bytearray()
    reaped = False

    def receive(timeout):
        if not select.select([fd], [], [], timeout)[0]:
            return False
        try:
            chunk = os.read(fd, 65536)
        except OSError as exc:
            if exc.errno == errno.EIO:
                return False
            raise
        data.extend(chunk)
        return bool(chunk)

    def wait_for(needle, start=0):
        deadline = time.monotonic() + 12
        while needle not in data[start:]:
            if time.monotonic() > deadline:
                raise AssertionError(f"Missing {needle!r}; output tail={bytes(data[-2500:])!r}")
            receive(0.1)

    try:
        wait_for(start_marker)
        if flow_control is not None:
            assert bool(termios.tcgetattr(fd)[0] & termios.IXON) == flow_control
        for keys, expected in actions:
            start = len(data)
            if isinstance(keys, int):
                os.kill(pid, keys)
            elif isinstance(keys, tuple):
                rows, cols = keys
                fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            elif keys is not None:
                os.write(fd, keys)
            if expected is not None:
                wait_for(expected, start)
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            receive(0.05)
            result, status = os.waitpid(pid, os.WNOHANG)
            if result:
                reaped = True
                assert os.waitstatus_to_exitcode(status) == exit_code, bytes(data[-2000:])
                return bytes(data)
        raise AssertionError(f"Editor did not exit; output tail={bytes(data[-2000:])!r}")
    finally:
        if not reaped:
            try:
                os.kill(pid, signal.SIGKILL)
                os.waitpid(pid, 0)
            except ProcessLookupError:
                pass
        os.close(fd)

def main():
    mano, rmano = [str(Path(p).resolve()) for p in sys.argv[1:]]
    with tempfile.TemporaryDirectory() as folder:
        p = Path(folder) / "document.txt"
        p.write_text("hello", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x05", b"Mano 9.3-rust"),  # Ctrl-E: end of line
            (b"!", b"Modified"),
            (b"\x1bu", b"hello"),         # Alt-U: undo
            (b"\x1be", b"Modified"),      # Alt-E: redo
            (b"\x13", b"Wrote "),         # Ctrl-S: save
            (b"\x18", None),              # Ctrl-X: exit
        ])
        assert p.read_text(encoding="utf-8") == "hello!"
        run_editor(rmano, [str(p)], [
            (b"\x12", b"Restricted mode"),
            (b"\x18", None),
        ])
        run_editor(mano, ["-v", str(p)], [
            (b"X", b"View mode"),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "hello!"
        # Test Nano defaults independently from the legacy exact-byte fixtures.
        p.write_text("abc", encoding="utf-8")
        run_editor(mano, [str(p)], [(b"\x05!", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None)], nano_defaults=True)
        assert p.read_bytes() == b"abc!\n"
        p.write_bytes(b"abcd")
        run_editor(mano, ["-L", str(p)], [(b"\x1ba", None), (b"\x05", None), (b"\x7f", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None)], nano_defaults=True)
        assert p.read_bytes() == b"abc"
        p.write_bytes(b"abcd")
        run_editor(mano, ["-LZ", str(p)], [(b"\x1ba", None), (b"\x05", None), (b"\x7f", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None)], nano_defaults=True)
        assert p.read_bytes() == b""
        p.write_bytes(b"a b\n")
        run_editor(mano, ["--whitespacedisplay", str(p)], [(b"\x18", None)], start_marker="a·b".encode(), nano_defaults=True)
        # Marked block indentation, undo and redo; binding aliases execute
        # the same real editor operations, not placeholder shortcuts.
        rc = Path(folder) / "block.manorc"
        rc.write_text("bind F2 indent main\nbind F3 unindent main\nbind F4 cutrestoffile main\nbind F5 fulljustify main\n")
        p.write_text("one\n\ntwo\nthree")
        run_editor(mano, ["--rcfile", str(rc), "-E", "-T4", str(p)], [
            (b"\x1ba", None), (b"\x1b[B\x1b[B\x05", None),
            (b"\x1bOQ", b"Modified"), (b"\x1bOR", None),
            (b"\x1bu", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None),
        ], ignore_rc=False)
        assert p.read_text() == "    one\n\n    two\nthree"
        p.write_text("one two\nthree\n\nfour five\nsix")
        run_editor(mano, ["--rcfile", str(rc), "-M", "-r40", str(p)], [
            (b"\x1b[15~", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None),
        ], ignore_rc=False)
        assert p.read_text() == "one two three\n\nfour five six"
        p.write_text("first\nsecond\nthird")
        run_editor(mano, ["--rcfile", str(rc), "+2", str(p)], [
            (b"\x1bOS", b"Cut to end of file"), (b"\x13", b"Wrote "), (b"\x18", None),
        ], ignore_rc=False)
        assert p.read_text() == "first\n"
        rc = Path(folder) / "palette.manorc"
        rc.write_text("set titlecolor #123456\nset promptcolor #2468ac\nset errorcolor #abcdef\nset keycolor #654321\nset selectedcolor #112233\n")
        p.write_text("colors\n")
        output = run_editor(mano, ["--rcfile", str(rc), str(p)], [
            (b"\x1ba", None), (b"\x05", b"\x1b[38;2;17;34;51m"),
            (b"\x06", b"\x1b[38;2;36;104;172m"), (b"not-found\r", b"Not found"),
            (b"\x18", None),
        ], ignore_rc=False)
        assert b"\x1b[38;2;18;52;86m" in output
        assert b"\x1b[38;2;101;67;33m" in output
        assert b"\x1b[38;2;171;205;239m" in output
        # Selection exports leave the source's path and bytes unchanged.
        target = Path(folder) / "export.txt"
        p.write_text("abc\ndef")
        run_editor(mano, [str(p)], [
            (b"\x1ba", None), (b"\x05", None), (b"\x0f", b"[Selection]"),
            (str(target).encode()+b"\r", b"Exported "), (b"\x18", None),
        ])
        assert target.read_bytes() == b"abc" and p.read_bytes() == b"abc\ndef"
        run_editor(mano, ["+2", str(p)], [
            (b"\x1ba", None), (b"\x05", None), (b"\x0f", b"[Selection]"),
            (b"\x1ba", b"Append"), (str(target).encode()+b"\r", b"Append/prepend to existing file?"),
            (b"y\r", b"Exported "), (b"\x18", None),
        ])
        assert target.read_bytes() == b"abcdef"
        run_editor(mano, [str(p)], [
            (b"\x1ba", None), (b"\x05", None), (b"\x0f", b"[Selection]"),
            (b"\x1bp", b"Prepend"), (str(target).encode()+b"\r", b"Append/prepend to existing file?"),
            (b"y\r", b"Exported "), (b"\x18", None),
        ])
        assert target.read_bytes() == b"abcabcdef"
        run_editor(mano, [str(p)], [
            (b"\x0f", b"File Name to Write:"), (b"\x1bd", b"[DOS]"),
            (b"\r", b"Wrote "), (b"\x18", None),
        ], nano_defaults=True)
        assert p.read_bytes() == b"abc\r\ndef\r\n"
        rc = Path(folder) / "navigation.manorc"
        rc.write_text('set punct "!"\nset brackets "]"\nbind F2 tabstospaces main\nbind F3 nextblock main\nbind F4 verbatim main\n')
        p.write_text("One!]   Two?  Three")
        run_editor(mano, ["--rcfile", str(rc), "-M", "-r40", str(p)], [
            (b"\x1bj", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None),
        ], ignore_rc=False)
        assert p.read_text() == "One!]  Two? Three"
        p.write_text("first\n\nsecond")
        run_editor(mano, ["--rcfile", str(rc), "-T4", str(p)], [
            (b"\x1bOR", None), (b"\x1bOQ", b"Tabs to spaces on"),
            (b"\t", b"Modified"), (b"\x1bOS", b"Verbatim Input"),
            (b"\x01", b"Verbatim inserted"), (b"\x13", b"Wrote "), (b"\x18", None),
        ], ignore_rc=False)
        assert p.read_bytes() == b"first\n\n    \x01second"
        rc = Path(folder) / "menus.manorc"
        rc.write_text("bind F2 flipreplace search\nbind F3 flipnewbuffer insert\nbind F4 flipconvert insert\nbind F5 cancel all\n")
        p.write_text("one one")
        run_editor(mano, ["--rcfile", str(rc), str(p)], [
            (b"\x06", b"Search: "), (b"\x1bOQ", b"Search to replace: "),
            (b"one\r", b"Replace with: "), (b"two\r", b"Replace?"),
            (b"a\r", b"Replaced 2 matches"), (b"\x13", b"Wrote "), (b"\x18", None),
        ], ignore_rc=False)
        assert p.read_text() == "two two"
        input_file = Path(folder) / "mixed.txt"
        input_file.write_bytes(b"a\r\nb\n")
        p.write_text("X")
        run_editor(mano, ["--rcfile", str(rc), str(p)], [
            (b"\x12", b"Insert file: "), (str(input_file).encode()+b"\r", b"Inserted file"),
            (b"\x13", b"Wrote "), (b"\x18", None),
        ], ignore_rc=False)
        assert p.read_bytes() == b"a\nb\nX"
        p.write_text("X")
        run_editor(mano, ["--rcfile", str(rc), str(p)], [
            (b"\x12", b"Insert file: "), (b"\x1bOS", b"No conversion"),
            (str(input_file).encode()+b"\r", b"Inserted file"), (b"\x13", b"Wrote "), (b"\x18", None),
        ], ignore_rc=False)
        assert p.read_bytes() == b"a\r\nb\nX"
        run_editor(mano, ["--rcfile", str(rc), str(p)], [
            (b"\x12", b"Insert file: "), (b"\x1bOR", b"Open file: "),
            (str(input_file).encode()+b"\r", b"Opened buffer"),
            (b"\x18", b"Buffer closed"), (b"\x06", b"Search: "),
            (b"\x1b[15~", b"Mano 9.3-rust"), (b"\x18", None),
        ], ignore_rc=False)
        # Command mode switching and pipe filters do not modify text until
        # a successful command's output is explicitly accepted.
        rc = Path(folder) / "commands.manorc"
        rc.write_text("bind F2 flipexecute insert\nbind F3 flippipe execute\nbind F4 discardbuffer writeout\n")
        p.write_text("abc")
        run_editor(mano, ["--rcfile", str(rc), str(p)], [
            (b"\x12", b"Insert file: "), (b"\x1bOQ", b"execute command: "),
            (b"\x1bOR", b"[Pipe]"), (b"tr a-z A-Z\r", b"Apply command output?"),
            (b"n\r", b"Command output discarded"),
            (b"\x12", b"Insert file: "), (b"\x1bOQ", b"execute command: "),
            (b"\x1bOR", b"[Pipe]"), (b"tr a-z A-Z\r", b"Apply command output?"),
            (b"y\r", b"Tool completed"), (b"\x13", b"Wrote "), (b"\x18", None),
        ], ignore_rc=False)
        assert p.read_bytes() == b"ABC"
        run_editor(mano, ["--rcfile", str(rc), str(p)], [
            (b"X", b"Modified"), (b"\x0f", b"File Name to Write: "),
            (b"\x1bOS", b"Discard unsaved changes?"), (b"n\r", b"Discard cancelled"),
            (b"\x0f", b"File Name to Write: "), (b"\x1bOS", b"Discard unsaved changes?"),
            (b"y\r", None),
        ], ignore_rc=False)
        assert p.read_bytes() == b"ABC"
        p.write_text("")
        run_editor(mano, [str(p)], [
            (b"\x1bv", b"Verbatim Input"), (b"0003b1", b"Verbatim inserted"),
            (b"\x1bv", b"Verbatim Input"), (b"41\r", b"Verbatim inserted"),
            (b"\x1bv", b"Verbatim Input"), (b"d800\r", b"Invalid verbatim input"),
            (b"\x13", b"Wrote "), (b"\x18", None),
        ])
        assert p.read_text() == "αA"
        # New editor commands exercise the actual key dispatch and file output.
        p = Path(folder) / "sample.rs"
        p.write_text("let x = 1;\n", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x1b3", b"Modified"),  # Alt-3: toggle comment
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "// let x = 1;\n"
        p.write_text("a a a", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x1br", b"Search to replace: "),
            (b"a\r", b"Replace with: "),
            (b"b\r", b"Replace?"),
            (b"n\r", b"Replace?"),
            (b"a\r", b"Replaced 2 matches"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "a b b"
        p.write_text("one two three", encoding="utf-8")
        run_editor(mano, ["-bM", "-r", "8", str(p)], [
            (b"\x05", b"Mano 9.3-rust"),
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "one two\nthree!"
        # Negative fill offsets are recalculated after a terminal resize.
        p.write_text("one two three", encoding="utf-8")
        run_editor(mano, ["-bM", "--fill=-72", str(p)], [
            ((30, 80), b"Mano 9.3-rust"),
            (b"\x05", b"Mano 9.3-rust"),
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "one two\nthree!"
        p.write_text("one two three", encoding="utf-8")
        run_editor(mano, ["-M", "-r-92", str(p)], [
            (b"\x1bj", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "one two\nthree"
        # Positions and searches must move the actual editing cursor, not just
        # update the displayed coordinates.
        p.write_text("top\n猫 Cat cat\nlast", encoding="utf-8")
        run_editor(mano, ["+-1,-1", str(p)], [
            (b"!", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "top\n猫 Cat cat\nlast!"
        p.write_text("猫 Cat cat", encoding="utf-8")
        run_editor(mano, ["+/cat", str(p)], [
            (b"!", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "猫 !Cat cat"
        p.write_text("猫 Cat cat", encoding="utf-8")
        run_editor(mano, ["+cr?c.t", str(p)], [
            (b"!", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "猫 Cat !cat"
        p.write_text("cat Cat", encoding="utf-8")
        run_editor(mano, ["--casesensitive", "--regexp", "+CR/Cat", str(p)], [
            (b"!", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "!cat Cat"
        run_editor(mano, ["+/missing", str(p)], [
            (b"\x18", None),
        ], start_marker=b"Startup search: not found")
        p.write_text("first\nsecond\nthird", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x1bg", b"Enter line,column: "),
            (b"++2,-1\r", b"Mano 9.3-rust"),
            (b"!", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "first\nsecond\nthird!"
        rc=Path(folder)/"brackets.rc"
        rc.write_text('set matchbrackets "«»"\n', encoding="utf-8")
        p.write_text("««nested»»", encoding="utf-8")
        run_editor(mano, ["--rcfile", str(rc), str(p)], [
            (b"\x1b]", b"Mano 9.3-rust"),
            (b"!", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None),
        ], ignore_rc=False)
        assert p.read_text(encoding="utf-8") == "««nested»!»"
        rc=Path(folder)/"whitespace.rc"
        rc.write_text('set whitespace ">."\nset whitespacedisplay\n', encoding="utf-8")
        p.write_text("\tA B", encoding="utf-8")
        run_editor(mano, ["--rcfile", str(rc), "--syntax=none", str(p)], [
            (b"\x1bp", b"A B"),
            (b"\x1bp", b"A.B"),
            (b"\x18", None),
        ], ignore_rc=False, start_marker=b"A.B")
        assert p.read_text(encoding="utf-8") == "\tA B"
        p.write_text("  one", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x1bi", b"Autoindent on"),
            (b"\x05", b"Mano 9.3-rust"),
            (b"\rtwo", b"Modified"),
            (b"\x13", b"Wrote "), (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "  one\n  two"
        p.write_text("one two three", encoding="utf-8")
        run_editor(mano, ["-M", "-r8", str(p)], [
            (b"\x1bh", b"Hard wrap on"), (b"\x05", b"Mano 9.3-rust"),
            (b"!", b"Modified"), (b"\x13", b"Wrote "), (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "one two\nthree!"
        p.write_text("first\nsecond\nthird", encoding="utf-8")
        run_editor(mano, ["-l", str(p)], [
            (b'\x1b"', b"Anchor toggled"),
            (b"\x0e", b"Mano 9.3-rust"),
            (b"\x0e", b"Mano 9.3-rust"),
            (b'\x1b"', b"Anchor toggled"),
            (b"\x1b'", b"Mano 9.3-rust"),  # Next anchor wraps to first.
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "), (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "!first\nsecond\nthird"
        p.write_text("lower", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x1bt", b"format command: "),
            (b"tr a-z A-Z\r", b"Apply formatter output?"),
            (b"y\r", b"Formatter applied"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "LOWER"
        run_editor(rmano, [str(p)], [
            (b"\x14", b"Restricted mode: external tools disabled"),
            (b"\x18", None),
        ])
        p.write_bytes(b"\xff\x80a")
        run_editor(mano, [str(p)], [
            (b"\x05", b"Byte mode"),
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_bytes() == b"\xff\x80a!"
        p.write_text("  abc", encoding="utf-8")
        run_editor(mano, ["-A", "-t", "--tabsize=4", str(p)], [
            (b"\x1b[H", b"Mano 9.3-rust"),
            (b"!", b"Modified"),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "  !abc"
        p.write_text("position", encoding="utf-8")
        env = {"XDG_STATE_HOME": str(Path(folder) / "state")}
        run_editor(mano, ["-P", str(p)], [
            (b"\x05", b"Mano 9.3-rust"),
            (b"\x18", None),
        ], env=env)
        run_editor(mano, ["-P", str(p)], [
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env)
        assert p.read_text(encoding="utf-8") == "position!"
        p.write_text("recover", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"!", b"Modified"),
            (signal.SIGTERM, b"Recovery saved: "),
        ], exit_code=1)
        assert p.read_text(encoding="utf-8") == "recover"
        recovery = list(Path(folder).glob("mano-recovery-*"))
        assert len(recovery) == 1 and recovery[0].read_text(encoding="utf-8") == "!recover"
        p.write_text("ab xx ab", encoding="utf-8")
        run_editor(mano, ["--regexp", str(p)], [
            (b"\x1br", b"Search to replace: "),
            (b"(a|ab)\r", b"Replace with: "),
            (b"\\1!\r", b"Replace?"),
            (b"a\r", b"Replaced 2 matches"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "ab! xx ab!"
        yaml = Path(folder) / "sample.yaml"
        yaml.write_text("", encoding="utf-8")
        run_editor(mano, [str(yaml)], [
            (b"\t", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert yaml.read_text(encoding="utf-8") == "  "
        p.write_text("a a a", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x1ba", b"Mano 9.3-rust"),
            (b"\x1b[C\x1b[C", b"Mano 9.3-rust"),
            (b"\x1br", b"Search to replace: "),
            (b"a\r", b"Replace with: "),
            (b"b\r", b"Replace?"),
            (b"a\r", b"Replaced 1 matches"),
            (b"\x1bu", b"Mano 9.3-rust"),
            (b"\x1be", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "b a a"
        p.write_text("x catalog cat", encoding="utf-8")
        run_editor(mano, ["-H", str(p)], [
            (b"\x06", b"Search: "),
            (b"\x1bwcat\r", b"Match found"),
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env)
        assert p.read_text(encoding="utf-8") == "x catalog !cat"
        run_editor(mano, ["-H", str(p)], [
            (b"\x06", b"Search: cat"),
            (b"\r", b"Match found"),
            (b"\x18", None),
        ], env=env)
        p.write_text("typo and typo", encoding="utf-8")
        run_editor(mano, ["-s", "echo typo", str(p)], [
            (b"\x1b$", b"spell command: "),
            (b"\r", b"Spell: typo -> "),
            (b"fixed\r", b"Corrected 2 words"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "fixed and fixed"
        lint = Path(folder) / "lint-demo.sh"
        lint.write_text("#!/bin/sh\nprintf '%s:1:2: first\\n%s:2:1: second\\n' \"$1\" \"$1\"\n", encoding="utf-8")
        lint.chmod(0o755)
        p.write_text("first\nsecond", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x1bl", b"lint command: "),
            (str(lint).encode()+b"\r", b"Diagnostic 1/2: first"),
            (b"\x1b>", b"Diagnostic 2/2: second"),
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "first\n!second"
        rc=Path(folder)/"custom.rc"
        rc.write_text('syntax demo "\\.demo$"\nformatter sed -i s/lower/UPPER/\n',encoding="utf-8")
        demo=Path(folder)/"sample.demo";demo.write_text("lower",encoding="utf-8")
        run_editor(mano, ["-f", str(rc), str(demo)], [
            (b"\x1bt", b"format command: "),
            (b"\r", b"Apply formatter output?"),
            (b"y\r", b"Formatter applied"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], ignore_rc=False)
        assert demo.read_text(encoding="utf-8") == "UPPER"
        html=Path(folder)/"magic_probe";html.write_text("<!DOCTYPE html>\n<html><body>Hello</body></html>\n",encoding="utf-8")
        run_editor(mano, ["-!", str(html)], [
            (b"\x1b3", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert html.read_text(encoding="utf-8").startswith("<!-- <!DOCTYPE html> -->\n")
        p.write_text("alpha alpine al", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x05", b"Mano 9.3-rust"),
            (b"\x1bw", b"Completion 1/2"),
            (b"\x1bw", b"Completion 2/2"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "alpha alpine alpine"
        p.write_text("", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x1b:", b"Recording macro"),
            (b"x", b"Modified"),
            (b"\x1b[200~yz\x1b[201~", b"Modified"),
            (b"\x1b:", b"Macro recorded"),
            (b"\x1b;", b"Macro replayed"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "xyzxyz"
        # Record a replace-all action and replay against newly inserted text.
        p.write_text("alpha alpha", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x1b:", b"Recording macro"),
            (b"\x1br", b"Search to replace:"),
            (b"alpha\r", b"Replace with:"),
            (b"beta\r", b"Replace?"),
            (b"a\r", b"Replaced 2 matches"),
            (b"\x1b:", b"Macro recorded"),
            (b"\x05 alpha", b"beta beta alpha"),
            (b"\x1b;", b"Macro replayed"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "beta beta beta"
        # If the number of replacement prompts changes, stop rather than
        # consume the next recorded editing key or read real terminal input.
        p.write_text("one one", encoding="utf-8")
        run_editor(mano, [str(p)], [
            (b"\x1b:", b"Recording macro"),
            (b"\x1br", b"Search to replace:"),
            (b"one\r", b"Replace with:"),
            (b"two\r", b"Replace?"),
            (b"y\r", b"Replace?"),
            (b"y\r", b"Replaced 2 matches"),
            (b"\x1b:", b"Macro recorded"),
            (b"\x05 one", b"two two one"),
            (b"\x1b;", b"Macro replay stopped"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text(encoding="utf-8") == "two two one"

        p.write_text("first\nabc-def next",encoding="utf-8")
        output=run_editor(mano, ["-xeqD", "-J12", "-@", "-y", "-X-", str(p)+":2:1"], [
            (b"\x1b[1;5C", b"Mano 9.3-rust"),  # Ctrl-Right to word end
            (b"!", b"Modified"),
            (b"\x0f", b"File Name to Write: "),
            (b"\r", b"Wrote "),
            (b"\x18", None),
        ])
        assert b"^X Exit   ^R Read File" not in output
        assert p.read_text(encoding="utf-8") == "first\nabc-def! next"
        p.write_text("abc",encoding="utf-8")
        output=run_editor(mano, ["-_", str(p)], [
            (b"\x05", b"Mano 9.3-rust"),
            (b"!", b"Modified"),
            (b"\x0f", b"File Name to Write: "),
            (b"\r", b"Wrote "),
            (b"\x18", None),
        ])
        assert b"^X Exit   ^R Read File" not in output
        assert p.read_text(encoding="utf-8") == "abc!"
        # Explicit execution history is reusable across opt-in sessions.
        run_editor(mano, ["-H", str(p)], [
            (b"\x14", b"execute command: "),
            (b"printf remembered\r", b"Tool completed"),
            (b"\x18", b"Buffer closed"),
            (b"\x18", None),
        ], env=env)
        run_editor(mano, ["-H", str(p)], [
            (b"\x14", b"execute command: "),
            (b"\x1b[A", b"execute command: printf remembered"),
            (b"\r", b"Tool completed"),
            (b"\x18", b"Buffer closed"),
            (b"\x18", None),
        ], env=env)
        # File options: repeated versioned backups and an unread buffer.
        backups=Path(folder)/"backups";backups.mkdir()
        p.write_text("unread original",encoding="utf-8")
        output=run_editor(mano, ["-nB", "-C", str(backups), str(p)], [
            (b"first", b"Modified"),
            (b"\x13", b"Replace unread file?"),
            (b"y\r", b"Wrote "),
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert b"unread original" not in output
        assert p.read_text()=="first!"
        assert (backups/(p.name+"~.1")).read_text()=="unread original"
        assert (backups/(p.name+"~.2")).read_text()=="first"
        fifo=Path(folder)/"stream";os.mkfifo(fifo)
        fd=os.open(fifo,os.O_RDONLY|os.O_NONBLOCK)
        try:
            run_editor(mano, ["-n", str(fifo)], [
                (b"pipe payload", b"Modified"),
                (b"\x13", b"Wrote "),
                (b"\x18", None),
            ])
            assert os.read(fd,4096)==b"pipe payload"
            assert fifo.is_fifo()
        finally:
            os.close(fd)
        root=Path(folder)/"operating";root.mkdir()
        local=root/"inside.txt";local.write_text("inside")
        alias=root/"escape";alias.symlink_to(p)
        run_editor(mano, ["--operatingdir="+str(root), "inside.txt"], [
            (b"\x1bo", b"Open file: "),
            (b"escape\r", b"Outside operating directory"),
            (b"\x14", b"Operating directory: external tools disabled"),
            (b"\x05", b"Mano 9.3-rust"),
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert local.read_text()=="inside!" and p.read_text()=="first!"
        p.write_text("> one two three")
        run_editor(mano, ["-b", "-Q^>+", "-r10", str(p)], [
            (b"\x05",b"Mano 9.3-rust"),
            (b"!",b"Modified"),
            (b"\x13",b"Wrote "),
            (b"\x18",None),
        ])
        assert p.read_text()=="> one two \n> three!"
        p.write_text("first line\n  next\ncontinued")
        run_editor(mano, ["-OM", "+2", str(p)], [
            (b"\x1bj", b"Modified"),
            (b"\x13",b"Wrote "),
            (b"\x18",None),
        ])
        assert p.read_text()=="first line\n  next continued"
        p.write_text("abcd")
        run_editor(mano, ["-d", "+1,2", str(p)], [
            (b"\x7f", b"Modified"),            # Backspace is now Delete.
            (b"\x1b[3~", b"Modified"),        # Delete is now Backspace.
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert p.read_text()=="cd"
        p.write_text("raw input")
        output=run_editor(mano, ["-Km", str(p)], [
            (b"\x05", b"Mano 9.3-rust"),
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ])
        assert b"\x1b[?1000h" not in output and p.read_text()=="raw input!"
        run_editor(mano, ["-p", str(p)], [(b"\x18", None)], flow_control=True)
        p.write_text("modern")
        run_editor(mano, ["-p/", str(p)], [
            (b"\x05", b"execute command: "),  # Modern Ctrl-E opens command.
            (b"\x1b", b"^Q Quit"),
            (b"\x18", b"Modified"),           # Ctrl-X cuts.
            (b"\x16", b"Mano 9.3-rust"),     # Ctrl-V pastes.
            (b"\x1a", b"Modified"),           # Ctrl-Z undoes paste.
            (b"\x19", b"Mano 9.3-rust"),     # Ctrl-Y redoes paste.
            (b"!", b"Modified"),
            (b"\x13", b"Wrote "),
            (b"\x11", None),                 # Ctrl-Q quits.
        ], flow_control=False)
        assert p.read_text()=="modern!"
        other=Path(folder)/"modern-open.txt";other.write_text("second buffer")
        run_editor(mano, ["--modernbindings", str(p)], [
            (b"\x0f", b"Open file: "),
            (str(other).encode()+b"\r", b"Opened buffer"),
            (b"\x11", b"Buffer closed"),
            (b"\x11", None),
        ])
        p.write_text("zero document")
        output=run_editor(mano, ["-0U", "--syntax=none", str(p)], [
            (b"\x03", b"Line 1, column 1"),
            (None, b"zero document"),  # Timeout restores the full edit window.
            (b"\x05", b"zero document"),
            (b"!", b"zero document!"),
            (b"\x0f", b"File Name to Write: "),
            (b"\r", b"Wrote "),
            (b"\x18", None),
        ], start_marker=b"zero document")
        assert b"Mano 9.3-rust" not in output and b"^X Exit" not in output
        assert p.read_text()=="zero document!"
        p.write_text("a"*150+"\nSTILL_VISIBLE"+"b"*140)
        run_editor(mano, ["-1", str(p)], [
            (b"\x05", b"STILL_VISIBLE"),  # Other lines must not scroll sideways.
            (b"\x18", None),
        ])
    print("Rust editor PTY smoke tests passed")

if __name__ == "__main__":
    main()
