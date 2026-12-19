# Native Rust port status

Mano is an incremental native Rust rewrite of the GNU nano-derived editor. The original C code remains the compatibility reference and is not compiled or linked into the Cargo binaries.

## Implemented editor functionality

- Editing, undo/redo, multi-buffer support, selection and navigation.
- Bundled original syntax definitions (44 files), fallback TOML highlighting, compound foreground/background, bold/italic and RGB colors, header/comment/tabgives, extendsyntax, multiline expressions, include globbing with cycle/depth checks and supported main-menu bindings. Linux and Android use a bounded platform POSIX ERE adapter, with Nano-style numbered replacement captures.
- Soft-wrap display, hard-wrap while typing, paragraph justification, line and paired comments, cycling word completion and anchors.
- File browser in filename prompts, filename completion, opt-in mouse selection and scroll, keyboard macros with editing/navigation and bracketed paste (no file prompts or external tools).
- Selection-aware interactive replacement with yes/no/all/cancel decisions and single-transaction undo, highlighted matches, literal/regex/whole-word search, prompt case/direction toggles, and navigable search/replacement/external-command history (persistence is opt-in; command strings may contain sensitive values).
- Opt-in cursor position persistence, advisory sidecar locking and best-effort recovery copies on terminal errors or termination signals. Restricted mode disables history, backups, locking, recovery copies and opening new files.
- Grapheme-aware rendering, horizontal cursor movement and deletion, UTF-8 input, consistent CRLF and classic Mac CR newline handling. Invalid UTF-8 files open in labeled lossless byte mode (Latin-1 mapping); edits outside U+0000..U+00FF are refused rather than silently transcoded.
- Explicitly invoked external commands, file-snapshot linter with diagnostic navigation, configured in-place snapshot or stdout formatter with confirmation, and interactive spelling-list correction (aspell list by default). Restricted mode blocks external tools. Terminal suspension on SIGTSTP, and Ctrl-Z when enabled.
- Configurable compact minibar, hidden help, blank title spacing, scrollbar, width guide, state flags, bold labels, browser/help cursor, half-window scrolling, and blank-aware soft-wrap. Word-boundary options, Ctrl-word deletion, existing-file colon positions, combined short flags and attached option values.
- Additional Nano CLI compatibility: syntax listing, smart home, new-buffer reads, cut-from-cursor, cursor position, save-on-exit, no-convert/Unix output and speller flags.
- Additional CLI/config settings for numbered backups, operating-directory file limits, initially blank named buffers (including Linux/Android named pipes), quotation prefixes, book-style paragraphs and optional trimming at wrap points. Named pipes are streamed directly, without disk recovery or backups; a reader must already be present, and an incomplete write may have delivered part of the stream. Operating-directory mode disables external tools, magic, and persistent history; canonical path checks are not a security sandbox.
- Remaining terminal CLI/config options: raw escape decoding (already used by Crossterm, with mouse disabled by `-K`), quick status expiry, Delete/Backspace swapping, Linux/Android terminal flow control, zero-chrome editing, single-line horizontal scrolling, and modern main-menu bindings (including updated shortcut labels and F1 help). `-p` is overridden by modern bindings. The title/status toggle `M-Z` is available when starting with `-0`; legacy anchor binding is retained otherwise.
- Signed fill widths (default `-8`) in CLI and manorc, resolved from the current terminal width when wrapping or justifying. Positive widths remain fixed.
- Startup positions with signed line/display-column coordinates, bare `+` before a filename, and first/last occurrence searches with case and regex mode modifiers. Interactive go-to supports signed coordinates and relative line jumps. Configurable `matchbrackets` supports nested Unicode bracket pairs, including angle brackets by default.
- Display-only whitespace markers (`set whitespace`, `set whitespacedisplay`, Meta-P), runtime autoindent and hard-wrap toggles, and Nano-style anchor shortcuts (Meta-Insert, Meta-PageUp/PageDown, Meta-double-quote and Meta-apostrophe). Meta-P now toggles whitespace, replacing its previous experimental next-anchor alias. Meta-H toggles hard wrapping to preserve Mano's existing Meta-L linter shortcut.
- Linux package-building script for a .deb and tar.gz per CI environment; checked-in Cargo.lock and locked CI builds.

## Remaining compatibility work

- Full Nano syntax/configuration parity: magic detection differences (optional external file command), additional directives, platform-specific multiline regex differences, all menu/shortcut bindings and exact option semantics. All 13 previously missing CLI switches are recognized and wired to behavior. Signed/dynamic fill and startup positions are implemented; exact startup viewport and search-history behavior still differ.
- Terminal-specific ambiguous-width and grapheme positioning parity, advanced visual wrap navigation and paragraph/selection behavior (including exact minibar and zero-mode behavior). Rendered clusters use UnicodeWidthStr; terminal/font behavior can still differ.
- Advanced search modes and history interoperability, platform-specific POSIX regex extensions and complete Nano replacement semantics.
- Exact Nano browser behavior, advanced completion ordering, advanced mouse handling, macro commands involving prompts and exact anchor and undo parity.
- Vim-compatible locking (current opt-in .mano.lock files remain as advisory lock inodes; the OS releases locks on process exit), suspend/resume parity with Nano, emergency recovery for additional signals and failure cases.
- Exact Nano spell correction, diagnostic navigation and formatter/linter semantics; external commands currently use bounded direct argv invocation, not shell syntax.
- Native decoding of additional character encodings, mixed newline modes, non-Linux ACL/xattr preservation and full backup/overwrite compatibility. Ordinary Linux xattrs are copied or saving fails; capability-bearing files are refused; ACL-specific and security-label testing remains incomplete.
- Large-file performance beyond cached line indexing, visual rows, dirty-state checks, line-local grapheme movement and syntax coloring, and comprehensive behavioral comparison against the C implementation.
- The arm64 Android cross-build workflow prepares candidate Termux binaries; real Termux runtime validation is still needed. Debian runtime validation, MSRV and packaging/install parity.

The Rust implementation intentionally refuses potentially destructive file operations, including overwriting unrelated files, replacing hard-linked files and changing ownership. Backups refuse to overwrite existing backups; `-B -C DIR` creates numbered copies. `-n` requires confirmation before replacing an existing regular file and rejects metadata changes since opening. Concurrent file changes can still race between the last comparison and atomic replacement. Locking coordinates only cooperating Mano Rust instances. Restricted editing is not a security sandbox.

The C reference and upstream notices should not be deleted until the port is verified. Keep new code under GPL-3.0-or-later.
