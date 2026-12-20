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
	sys_wait-h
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
	# Discover modules before importing: older distributions use legacy names
	# for some headers.  Never let gnulib-tool silently skip a required module.
	available=$(gnulib-tool --list) || {
		echo "Error: unable to list locally installed Gnulib modules." >&2
		exit 1
	}
	has_module() {
		printf '%s\n' "$available" | grep -Fxq -- "$1"
	}

	set --
	for module in $modules; do
		if has_module "$module"; then
			set -- "$@" "$module"
			continue
		fi
		case "$module" in
			stdarg-h) legacy=stdarg ;;
			sys_wait-h) legacy=sys_wait ;;
			wchar-h) legacy=wchar ;;
			*) legacy= ;;
		esac
		if [ -n "$legacy" ] && has_module "$legacy"; then
			printf 'Gnulib: using %s instead of %s\n' "$legacy" "$module"
			set -- "$@" "$legacy"
		else
			printf 'Error: required Gnulib module %s is unavailable' "$module" >&2
			if [ -n "$legacy" ]; then
				printf ' (also tried %s)' "$legacy" >&2
			fi
			printf '. Install a compatible local Gnulib package.\n' >&2
			exit 1
		fi
	done
	gnulib-tool --import "$@"
fi

echo "Autoreconf..."
autoreconf --install --symlink --force
echo "Done."
