#!/usr/bin/env bash
# Build from the Linux-generated distribution inside the MSYS2 MSYS shell.
set -euo pipefail
export LC_ALL=C.UTF-8
[[ $MSYSTEM == MSYS && $(uname -m) == x86_64 ]]
sha256sum -c SHA256SUMS
archives=(mano-*.tar.gz)
[[ ${#archives[@]} == 1 ]]
archive=${archives[0]}
root=$PWD/portable
bin=$root/usr/bin
release=$PWD/release
mkdir -p build "$bin" "$root/etc" "$root/doc" "$root/source" "$release"
tar -xzf "$archive" --strip-components=1 -C build
cp "$archive" "$root/source/"
cp COPYING.DOC build/{COPYING,README.md} "$root/"
cd build
./configure --prefix=/usr --sysconfdir=/etc --enable-utf8 --enable-nls \
    --disable-libmagic --disable-maintainer-mode --enable-option-checking=fatal
make -j"$(nproc)"
make check
make -C syntax DESTDIR="$root" install
make -C po DESTDIR="$root" install
test -s "$root/usr/share/locale/ru/LC_MESSAGES/mano.mo"
printf 'include /usr/share/mano/*.manorc\n' > "$root/etc/manorc"
cp doc/{*.html,mano-background.svg} "$root/doc/"

# A ZIP extracted by Explorer cannot rely on POSIX symbolic links.
install -m755 src/mano.exe "$bin/mano.exe"
cp "$bin/mano.exe" "$bin/rmano.exe"
# Copy the MSYS imports recursively. Never copy libraries from the Windows PATH.
copy_imports() {
    local dll imports
    imports=$(objdump -p "$1" | awk '/DLL Name:/ && $3 ~ /^msys-.*\.dll$/ {print $3}')
    for dll in $imports; do
        if [[ ! -f "$bin/$dll" ]]; then
            cp "/usr/bin/$dll" "$bin/"
            copy_imports "$bin/$dll"
        fi
    done
}
copy_imports "$bin/mano.exe"
test -s "$bin/msys-2.0.dll"

# Preserve the ncurses directory layout, including hexadecimal subdirectories.
for term in cygwin xterm xterm-256color vt220; do
    entry=$(find /usr/share/terminfo -name "$term" -print -quit)
    test -n "$entry"
    install -Dm644 "$entry" "$root$entry"
done

# Keep package versions, source locations and the available license notices
# beside the runtime, including when only Windows is selected for release.
mkdir "$root/licenses"
for dll in "$bin"/*.dll; do
    package=$(pacman -Qqo "/usr/bin/${dll##*/}")
    version=$(pacman -Q "$package" | cut -d' ' -f2)
    base=$package
    case "$package" in
        gcc-libs) base=gcc ;;
        libintl) base=gettext ;;
    esac
    printf '%s  %s %s\nhttps://mirror.msys2.org/msys/sources/%s-%s.src.tar.zst\n\n' \
        "${dll##*/}" "$package" "$version" "$base" "${version#*:}" >> "$root/licenses/SOURCES.txt"
    if [[ -d /usr/share/licenses/$package ]]; then
        cp -RL "/usr/share/licenses/$package" "$root/licenses/"
    fi
done

cd "$root"
zip -qr "$release/mano-windows-x86_64.zip" .
cd "$release"
sha256sum --binary -- mano-windows-x86_64.zip > SHA256SUMS
