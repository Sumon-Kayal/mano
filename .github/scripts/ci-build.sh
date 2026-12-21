#!/bin/sh
# Build the checked-out C sources on an Ubuntu runner. Extra arguments go to configure.
set -eu

sudo apt-get update
sudo apt-get install -y --no-install-recommends \
    build-essential autoconf automake autopoint gettext pkg-config gnulib \
    libncurses-dev libmagic-dev zlib1g-dev groff texinfo xz-utils

sh ./autogen.sh
./configure --enable-option-checking=fatal --sysconfdir=/etc "$@"
make -j"$(nproc)"
