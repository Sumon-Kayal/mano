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

Mano is maintained independently. Updates from GNU nano are integrated manually from upstream release tarballs. Mano keeps its own configuration, history files, translations and release process.

## What's new in 9.4

- Add `set modernbindings` before the first `bind` in your manorc to use familiar shortcuts such as Ctrl+Q to quit. Try them for one session with `mano --modernbindings`.
- Use `set arrowcolor black,sky` to customize the `<` and `>` markers for text beyond the screen edges. The markers remain visible in monochrome.
- Confirmation prompts recognize localized UTF-8 letters even when the terminal delivers a character in separate reads. In a bracketed paste, only the first character answers the prompt.
- Mano keeps a leading `~` intact when it cannot determine the home directory.
- Afrikaans brings the translation catalog count to 42.
- Windows 10/11 x64 joins the Linux and Termux build targets.

See [NEWS](NEWS) for release highlights and [ChangeLog](ChangeLog) for implementation details. Both preserve the original GNU nano history.

## Releases

Current source version: **9.4-mano**.

Check [Releases](https://github.com/Sumon-Kayal/mano/releases) for published builds. For temporary downloads, sign in to GitHub, open a successful run and choose the matching ZIP under **Artifacts**. These downloads expire 72 hours after upload.

- [Mano Release](https://github.com/Sumon-Kayal/mano/actions/workflows/mano-release.yml) builds the selected platforms on manual runs. Pull requests targeting `master` automatically build Ubuntu 24.04 and Ubuntu latest.
- [Test Builder CI](https://github.com/Sumon-Kayal/mano/actions/workflows/test-builder.yml) provides the Windows ZIP for pull requests, plus GCC default and Clang tiny Linux test builds.

Only a manual Mano Release run with a release tag can publish assets. You can also [build from Git](#build-from-source).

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

| 64-bit target | Files alongside `SHA256SUMS` in the Actions ZIP |
| --- | --- |
| Ubuntu 24.04 LTS (x86_64) | `mano-ubuntu-24.04-x86_64.tar.gz` |
| Ubuntu latest (x86_64) | `mano-ubuntu-latest-x86_64.tar.gz` and `mano-9.4-mano.tar.gz` (source) |
| Debian latest (x86_64) | `mano-debian-latest-x86_64.tar.gz` |
| Termux (aarch64) | `mano_9.4_aarch64.deb` for Android ARM64 |
| Windows 10/11 (x86_64) | `mano-windows-x86_64.zip` with the MSYS2 runtime |

The workflow pins every job and any new tag to the same source commit. Manual builds can run in parallel. Publications for the same tag wait in a queue. Select **All** for one draft containing every platform, or add platforms later to a published release that allows additional assets.

Each target has its own checksum file. Actions downloads include `SHA256SUMS`. The publisher checks package names, versions and checksums before upload. Before making a draft public it verifies the tag, the original run's marker and the complete remote file list with SHA-256 digests. It never replaces or deletes assets. Published assets remain available when the Actions downloads expire.

### Recover an interrupted release

1. Open the original **Mano Release** run. Within 72 hours of artifact upload, use **Re-run failed jobs** to reuse the same files. The publisher skips verified uploads and resumes only its own draft.
2. If the artifacts expired and GitHub still offers **Re-run all jobs**, use that option on the original run. It rebuilds the same commit. If a rebuilt file differs from an existing asset, use a fresh tag and review the old draft separately.
3. If an upload is stuck in `starter`, inspect the draft, release ID, tag, run marker and asset state. A maintainer can remove the confirmed incomplete asset from that draft and retry the original run. Preserve completed uploads. If the draft has unexpected files or the tag has moved, investigate before proceeding.

The release workflow pins GitHub actions to full commit IDs. When refreshing Termux tooling, update `TERMUX_PACKAGES_SHA` and `TERMUX_BUILDER_IMAGE_NAME` together and verify a blank-tag ARM64 build.

### Windows 10 and 11

Choose **Windows 10/11 (x86_64)** for 64-bit Intel and AMD PCs.

- **GitHub Actions** — Download **mano-windows-x86_64** and extract it once to get `mano-windows-x86_64.zip` and `SHA256SUMS`. The separate `windows-input` artifact contains source and build scripts. It has no executables.
- **Published release** — Download `mano-windows-x86_64.zip` and `SHA256SUMS-mano-windows-x86_64` together. Rename the checksum file to `SHA256SUMS`.

In PowerShell, open the folder containing those two files. Use a new destination folder for each build.

```powershell
$zip = 'mano-windows-x86_64.zip'
$expected = (Get-Content .\SHA256SUMS -Raw).Split(' ')[0]
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $expected) { throw 'Checksum mismatch' }
Expand-Archive -LiteralPath $zip -DestinationPath .\Mano
.\Mano\usr\bin\mano.exe --version
.\Mano\usr\bin\mano.exe notes.txt
```

Keep the extracted folder together. Both `usr\bin\mano.exe` and the restricted editor `usr\bin\rmano.exe` use the bundled DLLs, terminal definitions and translations. A separate MSYS2 installation or WSL is unnecessary. The supplied `etc\manorc` loads syntax definitions from `usr\share\mano`. This build uses filename and header patterns with libmagic disabled. External commands such as a spell checker require separate tools.

Open `doc\mano.html` for the offline manual or `doc\cheatsheet.html` for shortcuts. The `source` folder contains the matching Mano source archive. See `licenses\SOURCES.txt` for runtime package versions and source URLs.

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

The Termux package loads `$PREFIX/share/mano/*.manorc` through `$PREFIX/etc/manorc`. For temporary files Mano tries a writable `$TMPDIR`, then `$PREFIX/tmp` if the prefix is absolute, then `/data/data/com.termux/files/usr/tmp` before the system fallbacks.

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

Use `./configure --help` for build options and `mano --help` for common editor options. Word-boundary detection is a runtime setting. Use `mano --wordbounds` or add `set wordbounds` to your manorc.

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

With the build options above, Mano reads `/etc/manorc` if it exists, then the **first** personal file it finds in this order.

1. `~/.manorc`
2. `$XDG_CONFIG_HOME/mano/manorc` if `XDG_CONFIG_HOME` is set
3. `~/.config/mano/manorc`

Run `mano --rcfile FILE` to read only that file or `mano --ignorercfiles` to skip configuration entirely. If you have no personal configuration yet, run this from the configured source tree.

```sh
cp -n doc/sample.manorc ~/.manorc
```

To enable syntax highlighting, uncomment `include /usr/local/share/mano/*.manorc` in the sample you copied. Adjust the path for a different prefix. Run `mano --listsyntaxes` to see which definitions loaded.

To show tabs and spaces at startup, use `mano --whitespacedisplay` or add `set whitespacedisplay` to your manorc. Alt+P toggles the markers while editing. The [shortcut guide](doc/cheatsheet.html) covers both classic and modern bindings.

### History files

History is opt-in. Use `set historylog` (`-H`) to keep searches, replacements and commands in `search_history`. Use `set positionlog` (`-P`) to keep cursor positions and anchors for up to 200 files in `filepos_history`.

Mano uses `~/.mano/` if that directory already exists. Otherwise it uses `$XDG_DATA_HOME/mano/` when `XDG_DATA_HOME` is set, or `~/.local/share/mano/` by default. Restricted mode skips both history files.

## Development and translations

Three checks run on branch and tag pushes, pull request updates and merge queue entries. Each also supports manual runs from [Actions](https://github.com/Sumon-Kayal/mano/actions).

- [CodeQL](.github/workflows/codeql.yml) analyzes the C build, Python tests and GitHub Actions workflows.
- [Test Builder CI](.github/workflows/test-builder.yml) checks default GCC and tiny Clang builds on Linux. It calls [Mano Release](.github/workflows/mano-release.yml) in Windows-only test mode using the default runners. The test verifies both executables and saves an edited file in a Windows console. Test downloads include SHA-256 checksums and expire after 72 hours.
- [Feature regression](.github/workflows/feature-regression.yml) exercises editing, restricted mode, syntax definitions, the cat background and localized prompts in a terminal. It also tests release selection and checksum verification without publishing anything.

[Translation validation](.github/workflows/translations.yml) runs for changes to `po/`, `src/` or the validation workflow itself, on any pull request or a push to `master`. It can also run manually. It checks all 42 catalogs against 623 editor and 25 Gnulib message IDs and validates format strings. Untranslated entries are allowed. See [po/README](po/README) for the local translation workflow.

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
