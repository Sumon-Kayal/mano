#!/bin/sh
# Exercise autogen's module selection without network or real imports.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/bin" "$tmp/work"
export PATH="$tmp/bin:$PATH"
export TEST_TMP="$tmp"
cat > "$tmp/bin/gnulib-tool" <<'EOF'
#!/bin/sh
case "$1" in
	--list) cat "$TEST_TMP/modules" ;;
	--import) shift; printf '%s\n' "$@" > "$TEST_TMP/imported" ;;
	*) exit 1 ;;
esac
EOF
cat > "$tmp/bin/autoreconf" <<'EOF'
#!/bin/sh
touch "$TEST_TMP/autoreconf-called"
EOF
chmod +x "$tmp/bin/gnulib-tool" "$tmp/bin/autoreconf"
cd "$tmp/work"
# Extract the declared list so the fixture stays aligned with the script.
sed -n '/^modules="/,/^"/p' "$root/autogen.sh" | sed '1d;$d;s/^[[:space:]]*//' > "$tmp/modern"
grep -Fxq 'sys_wait-h' "$tmp/modern"
cp "$tmp/modern" "$tmp/modules"
printf '%s\n' stdarg sys_wait wchar >> "$tmp/modules"
sh "$root/autogen.sh"
cmp "$tmp/modern" "$tmp/imported"
test -f "$tmp/autoreconf-called"
# Old names only.
sed 's/^stdarg-h$/stdarg/;s/^sys_wait-h$/sys_wait/;s/^wchar-h$/wchar/' "$tmp/modern" > "$tmp/modules"
sh "$root/autogen.sh"
cmp "$tmp/modules" "$tmp/imported"
# Neither spelling of sys/wait.h is available.
sed '/^sys_wait-h$/d' "$tmp/modern" > "$tmp/modules"
rm -f "$tmp/imported" "$tmp/autoreconf-called"
if sh "$root/autogen.sh" > "$tmp/error" 2>&1; then
	echo "Missing sys/wait.h module was incorrectly accepted" >&2
	exit 1
fi
grep -F 'required Gnulib module sys_wait-h is unavailable (also tried sys_wait)' "$tmp/error"
test ! -e "$tmp/imported"
test ! -e "$tmp/autoreconf-called"
# Missing required module: fail before either import or autoreconf.
sed '/^regex$/d' "$tmp/modern" > "$tmp/modules"
rm -f "$tmp/imported" "$tmp/autoreconf-called"
if sh "$root/autogen.sh" > "$tmp/error" 2>&1; then
	echo "Missing module was incorrectly accepted" >&2
	exit 1
fi
grep -F 'required Gnulib module regex is unavailable' "$tmp/error"
test ! -e "$tmp/imported"
test ! -e "$tmp/autoreconf-called"
# Already imported sources remain usable without a new import.
mkdir -p lib m4
touch lib/Makefile.am m4/gnulib-comp.m4
sh "$root/autogen.sh"
test ! -e "$tmp/imported"
test -f "$tmp/autoreconf-called"
echo "Bootstrap module-selection tests passed."
