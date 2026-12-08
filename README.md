# Mano — A Nano Fork

Mano is an independently maintained fork of GNU nano 9.3, a lightweight terminal-based text editor.

Mano retains the familiar Pico-inspired interface and editing features while using its own executable names, configuration, history, translations and release infrastructure. It can coexist with GNU nano without replacing the system's nano installation.

## Features

- Familiar keyboard shortcuts and an integrated help viewer.
- Syntax highlighting, line numbers, soft wrapping and auto-indentation.
- Undo and redo, multiple buffers, and interactive search and replace.
- UTF-8 support, file browsing and configurable key bindings.
- Restricted editing mode through `rmano`.

## Releases

Current source version: **9.3-mano**.

Download published builds from the [Releases page](https://github.com/Sumon-Kayal/mano/releases). The Mano Release workflow builds on GitHub's latest Ubuntu x86-64 runner and produces a staged installation archive, a source archive and SHA-256 checksums.

## Build from source

On Ubuntu or Debian, install the build dependencies:

```sh
sudo apt update
sudo apt install build-essential autoconf automake autopoint gettext pkg-config \
  gnulib libncurses-dev libmagic-dev zlib1g-dev groff texinfo xz-utils git
```

Clone and build:

```sh
git clone https://github.com/Sumon-Kayal/mano.git
cd mano
sh ./autogen.sh
./configure --prefix=/usr/local --sysconfdir=/etc
make -j"$(nproc)"
make check
./src/mano --version
sudo make install
```

The bootstrap uses locally installed Gnulib or previously imported sources; it does not clone or synchronize upstream repositories.

For a generated release source archive, extract it and start with `./configure` instead of running the bootstrap. See [README.hacking](README.hacking) for development details.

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

## Development and translations

Mano is maintained independently. There is no automatic upstream source synchronization, release publishing to GNU infrastructure, or Translation Project download.

Translations are maintained manually using MTL and reviewed locally. See [po/README](po/README) for the catalog workflow.

Report issues or submit improvements through this repository:

- [Issues](https://github.com/Sumon-Kayal/mano/issues)
- [Pull requests](https://github.com/Sumon-Kayal/mano/pulls)
- [Builds](https://github.com/Sumon-Kayal/mano/actions)

## License and attribution

Mano derives from GNU nano, originally created by Chris Allegretta in 1999. The original contributors, Free Software Foundation copyright notices and project history are preserved. Mano is not an official GNU project.

The code is licensed under GPL-3.0-or-later, with applicable third-party exceptions. The documentation is also available under GFDL-1.2-or-later. See [COPYING](COPYING), [COPYING.DOC](COPYING.DOC), [AUTHORS](AUTHORS) and [THANKS](THANKS) for details.
