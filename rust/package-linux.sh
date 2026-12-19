#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
mkdir -p target/packages
version=9.3.0~rust2
arch=$(dpkg --print-architecture)
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
install -Dm755 target/release/mano "$root/usr/bin/mano"
install -Dm755 target/release/rmano "$root/usr/bin/rmano"
install -Dm644 COPYING "$root/usr/share/doc/mano-rust/copyright"
install -Dm644 README.md "$root/usr/share/doc/mano-rust/README.md"
install -Dm644 rust/PORTING.md "$root/usr/share/doc/mano-rust/PORTING.md"
mkdir -p "$root/DEBIAN"
# Build-specific glibc requirement from the linked executable.
glibc=$(getconf GNU_LIBC_VERSION | cut -d' ' -f2)
cat > "$root/DEBIAN/control" <<EOF
Package: mano-rust
Version: $version
Architecture: $arch
Maintainer: Mano contributors
Depends: libc6 (>= $glibc), libgcc-s1
Conflicts: mano
Section: editors
Priority: optional
Description: Experimental native Rust Mano terminal text editor
 Includes the mano and rmano executable programs.
EOF
dpkg-deb --root-owner-group --build "$root" "target/packages/mano-rust_${version}_${arch}.deb"
tar -C "$root" -czf "target/packages/mano-rust_${version}_${arch}.tar.gz" usr
dpkg-deb --info "target/packages/mano-rust_${version}_${arch}.deb"
