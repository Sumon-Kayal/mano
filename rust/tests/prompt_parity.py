#!/usr/bin/env python3
"""Compare observable filename-prompt editing with the C reference.

Pass the Rust binary and, optionally, a native C Mano binary. The same
input sequence and on-disk assertion run against each independently.
"""
import os
from pathlib import Path
import sys
import tempfile

from pty_smoke import run_editor


def exercise(binary, rust):
    with tempfile.TemporaryDirectory(prefix="mano-parity-") as tmp:
        root = Path(tmp)
        source = root / "chosen file.txt"
        source.write_bytes(b"INSERTED_CONTENT\n")
        target = root / "document.txt"
        target.write_bytes(b"INITIAL_CONTENT\n")
        env = {"LC_ALL": "C.UTF-8", "HOME": tmp, "XDG_CONFIG_HOME": tmp}
        path = os.fsencode(source)
        prompt = b"Insert file: " if rust else b"File to insert"
        run_editor(binary, ["-L", str(target)], [
            (b"\x12", prompt),
            # Word movement, legacy cursor keys, single-character deletion,
            # cut-to-end, copy of the complete answer, and clipboard paste.
            (b"X" + path + b" EXTRA", None),
            (b"\x01\x04\x05\x02\x05", None),
            (b"\x1b[1;5D\x02\x0b", None),
            (b"\x1b6\x0b\x15\r", b"INSERTED_CONTENT"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env, start_marker=b"INITIAL_CONTENT", nano_defaults=True)
        assert target.read_bytes() == b"INSERTED_CONTENT\nINITIAL_CONTENT\n", binary

        # The browser must expose a dotfile and support the C browser's exit key.
        subdir = root / "browser"
        subdir.mkdir()
        hidden = subdir / ".hidden"
        hidden.write_bytes(b"HIDDEN_CONTENT\n")
        target.write_bytes(b"INITIAL_CONTENT\n")
        run_editor(binary, ["-L", str(target)], [
            (b"\x12", prompt),
            (os.fsencode(subdir) + b"/\x14", b".hidden"),
            (b"\x18", prompt),
            (b"\x14", b".hidden"),
            (b"\x1b/\r", b"HIDDEN_CONTENT"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env, start_marker=b"INITIAL_CONTENT", nano_defaults=True)
        assert target.read_bytes() == b"HIDDEN_CONTENT\nINITIAL_CONTENT\n", binary

        # Both editors complete the same history prefix, newest-first,
        # cycle on the second Tab, and land at the earlier match.
        target.write_bytes(b"INITIAL_CONTENT\nalpha-one\nalpha-two\n")
        run_editor(binary, ["-L", str(target)], [
            (b"\x06", b"Search"),
            (b"alpha-one\r", None),
            (b"\x06", b"Search"),
            (b"\x0balpha-two\r", None),
            (b"\x06", b"Search"),
            (b"\x0balpha-\t\t\r!", None),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env, start_marker=b"INITIAL_CONTENT", nano_defaults=True)
        assert target.read_bytes() == b"INITIAL_CONTENT\n!alpha-one\nalpha-two\n", binary

        # Browser searches are case-insensitive basename matches, with
        # repeating a search moving to the next matching filename.
        (subdir / "a-target.txt").write_bytes(b"FIRST_CONTENT\n")
        (subdir / "b-target.txt").write_bytes(b"SECOND_CONTENT\n")
        (subdir / "z-other.txt").write_bytes(b"OTHER_CONTENT\n")
        target.write_bytes(b"INITIAL_CONTENT\n")
        run_editor(binary, ["-L", str(target)], [
            (b"\x12", prompt),
            (os.fsencode(subdir) + b"/\x14", b"b-target.txt"),
            (b"\x06", b"Search"),
            (b"TARGET\r\x1bf\r", b"SECOND_CONTENT"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env, start_marker=b"INITIAL_CONTENT", nano_defaults=True)
        assert target.read_bytes() == b"SECOND_CONTENT\nINITIAL_CONTENT\n", binary

        # Ambiguous filenames extend the common prefix and display choices
        # without leaving the prompt. A suffix then selects the desired file.
        complete = root / "completion"
        complete.mkdir()
        (complete / "prefix-alpha.txt").write_bytes(b"ALPHA_CONTENT\n")
        (complete / "prefix-beta.txt").write_bytes(b"BETA_CONTENT\n")
        target.write_bytes(b"INITIAL_CONTENT\n")
        run_editor(binary, ["-L", str(target)], [
            (b"\x12", prompt),
            (b"~/completion/pre\t", b"prefix-beta.txt"),
            (b"beta.txt\r", b"BETA_CONTENT"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env, start_marker=b"INITIAL_CONTENT", nano_defaults=True)
        assert target.read_bytes() == b"BETA_CONTENT\nINITIAL_CONTENT\n", binary

        # Single completion preserves the alias spelling, not the target.
        (complete / "alias.txt").symlink_to(complete / "prefix-alpha.txt")
        target.write_bytes(b"INITIAL_CONTENT\n")
        run_editor(binary, ["-L", str(target)], [
            (b"\x12", prompt),
            (b"~/completion/alia\t", b"alias.txt"),
            (b"\r", b"ALPHA_CONTENT"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env, start_marker=b"INITIAL_CONTENT", nano_defaults=True)
        assert target.read_bytes() == b"ALPHA_CONTENT\nINITIAL_CONTENT\n", binary

        # The Go To Directory prompt completes relative directories, not files.
        branch = subdir / "directory-only"
        branch.mkdir()
        (branch / "payload").write_bytes(b"DIRECTORY_CONTENT\n")
        (subdir / "directory-file").write_text("not a directory")
        target.write_bytes(b"INITIAL_CONTENT\n")
        run_editor(binary, ["-L", str(target)], [
            (b"\x12", prompt),
            (os.fsencode(subdir) + b"/\x14", b"directory-file"),
            (b"\x1bg", b"Directory"),
            (b"direc\t\r", b"payload"),
            (b"\x1b/\r", b"DIRECTORY_CONTENT"),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env, start_marker=b"INITIAL_CONTENT", nano_defaults=True)
        assert target.read_bytes() == b"DIRECTORY_CONTENT\nINITIAL_CONTENT\n", binary
        # Record a search prompt and replay it with the next occurrence.
        # Use separate writes around macro toggles; C records input bursts.
        target.write_bytes(b"INITIAL_CONTENT\nsecond\nsecond\n")
        record = b"Recording macro" if rust else b"Recording a macro"
        stopped = b"Macro recorded" if rust else b"Stopped recording"
        replayed = b"Macro replayed" if rust else b"!second"
        run_editor(binary, ["-L", str(target)], [
            (b"\x1b:", record),
            (b"\x06", b"Search"),
            (b"second\r!", b"!second"),
            (b"\x1b:", stopped),
            (b"\x1b;", replayed),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env, start_marker=b"INITIAL_CONTENT", nano_defaults=True)
        assert target.read_bytes() == b"INITIAL_CONTENT\n!second\n!second\n", binary

        # Go-to-line prompts also replay. Rust and the 9.3 C source
        # retain the previous macro after an empty recording; test that
        # separately because older C editors differ on this point.
        target.write_bytes(b"INITIAL_CONTENT\nsecond\nthird\n")
        run_editor(binary, ["-L", str(target)], [
            (b"\x1b:", record),
            (b"\x1bg", b"line"),
            (b"2,1\rQ", b"Qsecond"),
            (b"\x1b:", stopped),
            *([(b"\x1b:", record), (b"\x1b:", b"Cancelled")] if rust else []),
            (b"\x1b[1;5H", None),
            (b"\x1b;", b"Macro replayed" if rust else None),
            (b"\x13", b"Wrote "),
            (b"\x18", None),
        ], env=env, start_marker=b"INITIAL_CONTENT", nano_defaults=True)
        assert target.read_bytes() == b"INITIAL_CONTENT\nQQsecond\nthird\n", binary
    print(f"Prompt and browser parity fixtures passed: {binary}")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        raise SystemExit("Usage: prompt_parity.py RUST_MANO [C_MANO]")
    for i, binary in enumerate(sys.argv[1:]):
        exercise(str(Path(binary).resolve()), rust=(i == 0))
