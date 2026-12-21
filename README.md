# Mano — A Nano Fork

Mano is an independently maintained fork of [GNU nano](https://github.com/madnight/nano) 9.4, a lightweight terminal-based text editor.

Mano retains the familiar Pico-inspired interface and editing features while using its own executable names, configuration, history, translations and release infrastructure. It can coexist with GNU nano without replacing the system's nano installation.

## Purpose

Mano aims to provide a small, straightforward terminal editor with sensible defaults, including linewise scrolling and no automatic hard-wrapping. It preserves the familiar interface and key bindings inherited from GNU nano and Pico while retaining the additional editing conveniences described below.

## Features

- Familiar keyboard shortcuts and an integrated help viewer.
- Syntax highlighting, line numbers, soft wrapping and auto-indentation.
- Undo and redo, multiple buffers, and interactive search and replace.
- UTF-8 support, file browsing and configurable key bindings.
- Restricted editing mode through `rmano`.

## Appearance

The following is an illustrative view of the editor in its default full-screen layout:

```text
+--------------------------------------------------------------------+
| Mano 9.4-mano                  filename                   Modified |
+--------------------------------------------------------------------+
| This is the text window, displaying the contents of a buffer.       |
|                                                                    |
| The title bar shows the editor version, the filename, and whether  |
| the buffer has been modified.                                      |
|                                                                    |
| The status bar displays feedback or prompts for additional input.  |
| The bottom two rows show commonly used keyboard shortcuts.         |
|                                                                    |
+--------------------------------------------------------------------+
|                       [ Some status message ]                      |
| ^G Help       ^O Write Out   ^F Where Is   ^K Cut     ^T Execute    |
| ^X Exit       ^R Read File   ^\\ Replace    ^U Paste   ^J Justify    |
+--------------------------------------------------------------------+
```

The caret (`^`) represents Ctrl. Available shortcuts and the exact layout depend on your terminal size, configuration, and current editing mode. Git builds may display a revision instead of the release version.

### Monochrome cat background

Mano displays a dim, centered ASCII portrait derived from its [cat artwork (SVG)](doc/mano-background.svg) in empty editing buffers. It scales down to fit the available terminal cells, hides on very small screens, and disappears when the buffer contains text. The portrait is display-only and is never inserted into saved files. This works through ordinary curses text output, including Linux consoles, SSH and Termux, without an image protocol or a graphics library. It is a character-art approximation, not direct SVG rendering.

To disable it for a session, run `MANO_NO_CAT_BACKGROUND=1 mano`. Set the environment variable in your shell configuration to disable it permanently. The original SVG is also installed with the documentation for terminal emulators that support graphical backgrounds.

## Origin

GNU nano was started in 1999 by Chris Allegretta as a freely distributable alternative to Pico, whose distribution terms and missing features posed limitations at the time. Nano retained Pico's approachable interface while adding capabilities such as undo and redo, regular-expression search and replace, syntax highlighting and multiple buffers.

Mano builds on GNU nano 9.4 as an independent fork, retaining that editing philosophy while maintaining its own development, configuration and release infrastructure.

## What's new in 9.4

- Modern key bindings and configurable continuation-marker colors, including visible markers in monochrome mode.
- Safer home-directory expansion and history storage.
- Updated lock-file version labels and translation validation.
- The runtime `--wordbounds` option remains available; it is not a configure option.

## Releases

Current source version: **9.4-mano**.

Download published builds from the [Releases page](https://github.com/Sumon-Kayal/mano/releases). Maintainers publish releases manually. Pushing a tag does not start the Mano Release workflow.

### Manual builds and releases

Open [Actions](https://github.com/Sumon-Kayal/mano/actions), select **Mano Release**, then **Run workflow**. GitHub shows the manual form when `.github/workflows/mano-release.yml` is on the repository's default branch.

- **Architecture** is required and defaults to **All**. Choose one of the four 64-bit targets below to build it alone.
- **Use workflow from** selects the source branch and defaults to the branch configured in GitHub settings. Choose a branch containing this workflow. For the CLI, use `gh workflow run mano-release.yml --ref master`. The run summary shows the source version and commit.
- **Release tag** is optional. Leave it blank for download links in the run summary. Sign in to GitHub to use the links within 72 hours of upload. Enter a tag such as `v9.4-mano` to publish the selected builds after all requested checks pass.
- **Full regression** optionally tests all 256 combinations of the eight `nano-regress` switches in 16 Ubuntu jobs.

| 64-bit target | Download |
| --- | --- |
| Ubuntu 24.04 LTS (x86_64) | Installation archive |
| Ubuntu latest (x86_64) | Installation archive and source archive |
| Debian latest (x86_64) | Installation archive |
| Termux (aarch64) | Android ARM64 `.deb` package |

The workflow pins every job and any new tag to the same source commit. It checks the tag again before uploading files and before publishing a new draft. You can add more platforms to a published release without replacing assets. Each target has its own checksum file. Actions downloads include `SHA256SUMS`. Published release assets remain available after the Actions downloads expire.

If publishing stops partway through, use **Re-run failed jobs** on the original run to resume its draft with the same build artifacts. The workflow skips files whose SHA-256 digests match and uploads only missing files. If an existing file differs or GitHub cannot verify its digest, the workflow stops before uploading anything. Use a new tag for a different build.

Ubuntu 24.04 also tests compatibility with the base of Linux Mint 22. The Termux job uses the official Termux package builder and Mano's own generated source archive. Check that `dpkg --print-architecture` reports `aarch64` in Termux.

After a successful Termux build, download and extract its Actions artifact, then run the following inside Termux with the actual package filename:

```sh
sha256sum -c SHA256SUMS
apt install ./mano_VERSION_ARCH.deb
mano --version
```

The Termux package uses the app's standard prefix and does not require root or a Debian proot. On Android, temporary files prefer a writable `TMPDIR`, then `PREFIX/tmp` or the standard Termux temporary directory. Build availability and Android runtime compatibility depend on successful platform tests.

## Build from source

On Ubuntu or Debian, install the build dependencies:

```sh
sudo apt update
sudo apt install build-essential autoconf automake autopoint gettext pkg-config \
  gnulib libncurses-dev libmagic-dev zlib1g-dev groff texinfo xz-utils git
```

Clone the C development branch and build Mano with these commands.

```sh
git clone --branch master https://github.com/Sumon-Kayal/mano.git
cd mano
sh ./autogen.sh
./configure --prefix=/usr/local --sysconfdir=/etc
make -j"$(nproc)"
make check
./src/mano --version
sudo make install
```

The bootstrap uses locally installed Gnulib or previously imported sources. It prefers `stdarg-h`, `sys_wait-h` and `wchar-h` and falls back to `stdarg`, `sys_wait` and `wchar` on older distributions. Missing required modules stop the build with a diagnostic. The workflow also tests Ubuntu 24.04, the base of Linux Mint 22.

### Build from a release source archive

Download the generated source tarball from the Releases page (not GitHub's automatically generated source ZIP or tarball), install the build dependencies above, and run:

```sh
tar -xzf mano-9.4-mano.tar.gz
cd mano-9.4-mano
./configure --prefix=/usr/local --sysconfdir=/etc
make -j"$(nproc)"
make check
sudo make install
```

Adjust the archive and directory names for the version you download. Use `--prefix` to select another installation directory and `--sysconfdir=/etc` to read the system configuration from `/etc/manorc`.

See [README.hacking](README.hacking) for development details.

## Usage

```sh
mano filename.txt
rmano filename.txt
mano --help
mano --version
```

Use `man mano`, `man rmano`, `man manorc` or `info mano` for documentation.

## Configuration

With the build options above, Mano uses the following independent paths:

| Purpose | Path |
| --- | --- |
| System configuration | `/etc/manorc` |
| Personal configuration | `~/.manorc` |
| XDG configuration | `${XDG_CONFIG_HOME:-$HOME/.config}/mano/manorc` |
| Syntax definitions | `/usr/local/share/mano/*.manorc` |
| History data | `~/.mano/` (if present), otherwise the Mano directory under XDG data home |

To start with the generated sample configuration, if you do not already have a personal configuration:

```sh
cp -n doc/sample.manorc ~/.manorc
```

Edit the file and uncomment the syntax include line if desired.

To use modern keyboard shortcuts, put `set modernbindings` before the first `bind` command in your `.manorc`. For example, Ctrl+Q quits and Ctrl+S saves. Use `set arrowcolor black,sky` to customize the `<` and `>` markers that indicate text beyond the edge of the screen.

## Development and translations

Mano is maintained independently. There is no automatic upstream source synchronization, release publishing to GNU infrastructure, or Translation Project download.

Three checks run on branch and tag pushes, pull request updates and merge queue entries. Each also supports manual runs from [Actions](https://github.com/Sumon-Kayal/mano/actions).

- [CodeQL](.github/workflows/codeql.yml) analyzes the C build, Python tests and GitHub Actions workflows.
- [Test Builder CI](.github/workflows/test-builder.yml) checks default GCC and tiny Clang builds, verifies the installed `mano` and `rmano`, and provides test downloads with SHA-256 checksums for 72 hours.
- [Feature regression](.github/workflows/feature-regression.yml) exercises editing, restricted mode, syntax definitions, the cat background and localized prompts in a terminal. It also tests release selection and checksum verification without publishing anything.

Afrikaans joins the 41 existing translation catalogs in Mano 9.4, bringing the total to 42 locales. Translation CI checks 623 editor and 25 Gnulib message IDs per locale for missing or stale entries and validates format strings. Untranslated entries are permitted; catalogue synchronization does not imply complete translation or native-language proofreading. Translations are maintained manually using MTL and reviewed locally. See [po/README](po/README) for the catalog workflow.

## Project and bug reports

For bug reports, include the output of `mano --version`, your operating system and terminal, steps to reproduce the problem, and the expected and actual behavior.

Use this repository for support, release announcements and development discussions:

- [Issues](https://github.com/Sumon-Kayal/mano/issues)
- [Pull requests](https://github.com/Sumon-Kayal/mano/pulls)
- [Builds](https://github.com/Sumon-Kayal/mano/actions)

## License and attribution

Mano derives from GNU nano, originally created by Chris Allegretta in 1999. The original contributors, Free Software Foundation copyright notices and project history are preserved. Mano is not an official GNU project.

The code is licensed under GPL-3.0-or-later, except for two functions inherited from BusyBox under a BSD license and any applicable third-party license notices. The documentation is also available under GFDL-1.2-or-later. See [COPYING](COPYING), [COPYING.DOC](COPYING.DOC), [AUTHORS](AUTHORS) and [THANKS](THANKS) for details.

A copyright year range denotes every year in that interval.
