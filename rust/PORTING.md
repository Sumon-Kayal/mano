# Native Rust port status

This is an incremental rewrite of Mano 9.3, with the original C implementation preserved as a behavioral reference. Cargo builds native Rust binaries without compiling or linking the editor's C sources. Dependencies are third-party Rust crates; some may use platform APIs or native system libraries.

## Implemented in the initial port

- Editing buffer with Unicode scalar positions and delta-based undo and redo.
- Curses-independent terminal rendering through Crossterm, viewport scrolling, selection and cat background.
- Search and replace through Rust regex, multiple independent buffers, basic file operations and shortcuts.
- English-only interface, partial manorc settings, read-only and restricted modes.
- File I/O tests, editor model tests and PTY smoke tests.

## Outstanding compatibility work

- Syntax highlighting and the complete manorc parser (syntax/include/bind/unbind and other directives).
- Soft wrapping, hard wrapping, justification, comment toggling, advanced paragraph and selection commands.
- Interactive file browser, filename completion, word completion, mouse support.
- Per-match replacement prompts, full search modes and history, POSIX regex parity.
- File locking, persistent cursor/search history, emergency recovery, signals and suspend/resume.
- Macro recording/playback, anchors, spell checker, linter, formatter, execution tools.
- Exact terminal width behavior for grapheme clusters, combining characters and emoji sequences.
- Non-UTF-8 file editing, all newline modes, filesystem metadata (ACLs/xattrs), fully compatible backup and overwrite policy.
- Large-file performance: current in-memory vector and line scanning are not optimized for very large files.
- All remaining Nano CLI switches and behavioral comparison against the C implementation.
- Packaging for Linux distributions and Termux, full runtime/platform validation and dependency lockfile.

The Rust implementation intentionally refuses some file operations that are unsafe with its current atomic-save model, including saving over unrelated files, replacing hard-linked files, and changing file ownership. Backups currently refuse to overwrite an existing backup file. Concurrent file changes can still race between the final comparison and atomic replacement. Restricted editing is not a security sandbox.

The C reference and upstream notices should not be deleted until the port is verified. Keep new code under GPL-3.0-or-later.
