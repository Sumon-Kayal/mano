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

See [NEWS](NEWS) for Mano's version history and the original GNU nano release notes.

## Releases

Current source version: **9.4-mano**.

For a published version, check [Releases](https://github.com/Sumon-Kayal/mano/releases). If the version or platform you need is missing, sign in to GitHub, open a successful [Mano Release run](https://github.com/Sumon-Kayal/mano/actions/workflows/mano-release.yml) and download the matching ZIP under **Artifacts**. These downloads expire after 72 hours. You can also [build from Git](#build-from-source).

See [Windows 10 and 11](#windows-10-and-11) for the portable ZIP or [Install on Termux](#install-on-termux) for Android.

### Manual builds and releases

Maintainers can start a build from [Actions](https://github.com/Sumon-Kayal/mano/actions) → **Mano Release** → **Run workflow**. Pushing a tag does not start the workflow.

- **Architecture** is required and defaults to **All**. Choose one of the five 64-bit targets below to build it alone.
- **Linux runner** defaults to `auto`. Each Ubuntu target uses its matching host, while Debian, Termux, Windows source preparation and the optional regression jobs use `ubuntu-latest`. Choose `ubuntu-latest`, `ubuntu-26.04`, `ubuntu-24.04` or `ubuntu-22.04` to pin the host for these jobs. A different Ubuntu target builds inside its matching container. Debian always builds inside `debian:latest`.
- **Windows runner** controls the Windows build and console test. Choose `windows-latest` (default), `windows-2025`, `windows-2025-vs2026` or `windows-2022`. The same portable ZIP targets Windows 10 and 11 x64.
- **Use workflow from** selects the source branch and defaults to the branch configured in GitHub settings. Choose a branch containing this workflow. For the CLI, use `gh workflow run mano-release.yml --ref master`. The run summary shows the source version and commit.
- **Release tag** is optional. Leave it blank for download links in the run summary. Sign in to GitHub to use the links within 72 hours of upload. Enter a tag such as `v9.4-mano` to publish the selected builds after all requested checks pass.
- **Full regression** optionally tests all 256 combinations of the eight `nano-regress` switches in 16 Ubuntu jobs.

For example, to build only the Windows ZIP on Windows Server 2022 with source preparation on Ubuntu 24.04, run the following command. The blank release tag keeps the result in Actions.

```sh
gh workflow run mano-release.yml --ref master \
  -f architecture='Windows 10/11 (x86_64)' \
  -f linux_runner=ubuntu-24.04 -f windows_runner=windows-2022
```

| 64-bit target | Download |
| --- | --- |
| Ubuntu 24.04 LTS (x86_64) | Installation archive |
| Ubuntu latest (x86_64) | Installation archive and source archive |
| Debian latest (x86_64) | Installation archive |
| Termux (aarch64) | Android ARM64 `.deb` package |
| Windows 10/11 (x86_64) | Portable ZIP with `mano.exe`, `rmano.exe` and the MSYS2 runtime |

The workflow pins every job and any new tag to the same source commit. Manual builds can run in parallel. Publications for the same tag wait in a queue. Select **All** for one draft containing every platform, or add platforms later to a published release that allows additional assets.

Each target has its own checksum file. Actions downloads include `SHA256SUMS`. The publisher checks package names, versions and checksums before upload. Before making a draft public it verifies the tag, the original run's marker and the complete remote file list with SHA-256 digests. It never replaces or deletes assets. Published assets remain available when the Actions downloads expire.

### Recover an interrupted release

1. Open the original **Mano Release** run. Within 72 hours of artifact upload, use **Re-run failed jobs** to reuse the same files. The publisher skips verified uploads and resumes only its own draft.
2. If the artifacts expired and GitHub still offers **Re-run all jobs**, use that option on the original run. It rebuilds the same commit. If a rebuilt file differs from an existing asset, use a fresh tag and review the old draft separately.
3. If an upload is stuck in `starter`, inspect the draft, release ID, tag, run marker and asset state. A maintainer can remove the confirmed incomplete asset from that draft and retry the original run. Preserve completed uploads. If the draft has unexpected files or the tag has moved, investigate before proceeding.

The release workflow pins GitHub actions to full commit IDs. When refreshing Termux tooling, update `TERMUX_PACKAGES_SHA` and `TERMUX_BUILDER_IMAGE_NAME` together and verify a blank-tag ARM64 build.

### Windows 10 and 11

Choose **Windows 10/11 (x86_64)** for 64-bit Intel and AMD PCs. For an Actions download, extract the **mano-windows-x86_64** artifact first. It contains `mano-windows-x86_64.zip` and `SHA256SUMS`. For a published release, download the ZIP and `SHA256SUMS-mano-windows-x86_64` together and rename the checksum file to `SHA256SUMS`.

In PowerShell, open the folder containing those two files. Use a new destination folder for each build.

```powershell
$zip = 'mano-windows-x86_64.zip'
$expected = (Get-Content .\SHA256SUMS -Raw).Split(' ')[0]
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $expected) { throw 'Checksum mismatch' }
Expand-Archive -LiteralPath $zip -DestinationPath .\Mano
.\Mano\usr\bin\mano.exe --version
.\Mano\usr\bin\mano.exe notes.txt
```

Keep the extracted folder together. The editor uses its bundled DLLs, terminal definitions, translations and syntax files. A separate MSYS2 installation or WSL is unnecessary. Use `rmano.exe` in the same folder for restricted mode. External commands such as a spell checker require separate tools. This build uses filename and content patterns for syntax detection with libmagic disabled.

### Install on Termux

Run `dpkg --print-architecture` in Termux. Use this package only if it reports `aarch64`. The official Termux package builder builds the Android package from Mano's generated source archive. It runs directly in Termux without root or a Debian proot.

Download the **mano-termux-aarch64** artifact and extract the ZIP in Android's Download folder. If you use a published release, download the `.deb` and `SHA256SUMS-mano-termux-aarch64` together and rename the checksum file to `SHA256SUMS`.

If Termux cannot read shared storage, run `termux-setup-storage` and grant access. Start in the folder containing both files. If your extractor placed them directly in Download, use `cd /sdcard/Download` on the first line. These commands copy both files to a private temporary directory and check the package before installation.

```sh
cd /sdcard/Download/mano-termux-aarch64 &&
pkgdir=$(mktemp -d) &&
cp SHA256SUMS mano_9.4_aarch64.deb "$pkgdir/" &&
cd "$pkgdir" &&
sha256sum -c SHA256SUMS &&
dpkg -i ./mano_9.4_aarch64.deb &&
cd "$HOME" &&
hash -r &&
mano --version
```

For another version, use the exact filename listed in `SHA256SUMS`. On a fresh install, replace the `dpkg -i` command with `apt install ./mano_9.4_aarch64.deb` to let APT install missing dependencies. You can upgrade an existing installation directly.

After installation on ARM64 Android, `mano --version` reported `9.4-mano` with `--disable-nls --enable-utf8`. This build supports UTF-8 text and uses English interface messages.

Termux uses `$PREFIX/etc/manorc` for system settings and `$PREFIX/share/mano/` for syntax files. For temporary files Mano tries a writable `$TMPDIR`, then `$PREFIX/tmp` or the standard Termux temporary directory.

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

The **Ubuntu latest** job produces the source tarball. Extract it from the `mano-ubuntu-latest-x86_64` Actions ZIP or use the matching asset on [Releases](https://github.com/Sumon-Kayal/mano/releases) when published. GitHub's automatic source archives lack the generated `configure` script. Install the build dependencies above and run these commands from the directory containing the tarball.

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

To show tabs and spaces at startup, use `mano --whitespacedisplay` or add `set whitespacedisplay` to `~/.manorc`. Alt+P toggles the markers while editing. The [shortcut guide](doc/cheatsheet.html) covers both classic and modern bindings.

## Development and translations

Mano is maintained independently. There is no automatic upstream source synchronization, release publishing to GNU infrastructure, or Translation Project download.

Three checks run on branch and tag pushes, pull request updates and merge queue entries. Each also supports manual runs from [Actions](https://github.com/Sumon-Kayal/mano/actions).

- [CodeQL](.github/workflows/codeql.yml) analyzes the C build, Python tests and GitHub Actions workflows.
- [Test Builder CI](.github/workflows/test-builder.yml) checks default GCC and tiny Clang builds on Linux. It calls [Mano Release](.github/workflows/mano-release.yml) in Windows-only test mode using the default runners. The test verifies both executables and saves an edited file in a Windows console. Test downloads include SHA-256 checksums and expire after 72 hours.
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
x
