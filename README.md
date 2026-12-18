# Mano — native Rust rewrite (experimental)

Mano is an independently maintained fork of [GNU nano](https://github.com/madnight/nano) 9.3. This branch develops an English-only native Rust implementation of the terminal editor. The C implementation remains in the repository as a reference; it is not linked into the Cargo binaries.

**Development status:** initial Rust port, not a complete replacement for GNU nano 9.3 or the established C version of Mano. See [Rust port status](rust/PORTING.md).

## Build and test

Install a current stable Rust toolchain and Cargo, then run:

~~~sh
cargo build --release
cargo test --all-targets
cargo run -- filename.txt
cargo run --bin rmano -- filename.txt
~~~

The binaries are available in target/release as mano and rmano. Install locally with cargo install --path . --bins. Cargo obtains its dependencies on the first build; the editor itself does not require a network connection.

## Implemented features

- Native terminal UI with Nano-style shortcuts and integrated help.
- UTF-8 text editing, linewise scrolling, line numbers, selection, cut/copy/paste, autoindent and configurable tab size.
- Undo and redo, multiple buffers, bracket matching and word navigation.
- Literal and regular expression searching, confirmed replace-all, go to line and column.
- UTF-8 file reading, CRLF preservation for consistently CRLF files, atomic file replacement, external modification detection, optional non-overwriting backups.
- Independent manorc configuration subset, view mode and limited restricted editing through rmano.
- Monochrome ASCII cat background (disable with MANO_NO_CAT_BACKGROUND or --no-cat).

Run mano --help for supported options. Some Nano shortcuts and configuration directives are not yet implemented. Restricted mode is an application policy, not an OS security sandbox.

## Tests and compatibility

The Rust workflow runs Cargo tests and a Linux pseudo-terminal smoke test. Ubuntu, Debian and native Termux release packaging are not yet implemented for the Rust port. The earlier C build and documentation are preserved in [README.c.md](README.c.md).

## License

GPL-3.0-or-later. Original GNU nano contributor credits, copyright notices and project history are retained; see [COPYING](COPYING), [AUTHORS](AUTHORS) and [THANKS](THANKS).
