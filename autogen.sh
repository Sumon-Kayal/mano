#!/bin/sh
# Generate configure & friends for GIT users.

set -eu

modules="
	canonicalize-lgpl
	futimens
	getdelim
	getline
	getopt-gnu
	glob
	isblank
	iswblank
	lstat
	mkstemps
	nl_langinfo
	regex
	rewinddir
	sigaction
	snprintf-posix
	stdarg-h
	strcase
	strcasestr-simple
	strnlen
	sys_wait
	vsnprintf-posix
	wchar-h
	wctype-h
	wcwidth
	windows-stat-timespec
"

# Use only a locally installed Gnulib or previously imported sources.
if [ ! -f lib/Makefile.am ] || [ ! -f m4/gnulib-comp.m4 ]; then
	command -v gnulib-tool >/dev/null 2>&1 || {
		echo "Install Gnulib locally before bootstrapping." >&2
		exit 1
	}
	gnulib-tool --import ${modules}
fi

echo "Autoreconf..."
autoreconf --install --symlink --force
echo "Done."
