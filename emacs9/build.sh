#!/bin/sh
# Part of emacs9, GNU Emacs for 9front.
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds all of Emacs but its dump, which only 9front can make: see dump.sh. emacs9.bzl sets the
# variables. TOP is where it will be installed, which Emacs has to know.
set -eu
root=$PWD
case $OUT in /*) out=$OUT ;; *) out=$root/$OUT ;; esac
work=$(mktemp -d "$root/work.XXXXXX")
log=$work/log

run() {
	if ! "$@" >>"$log" 2>&1; then
		grep -E 'error:|\*\*\*|undefined symbol' "$log" | head -40 >&2
		tail -30 "$log" >&2
		exit 1
	fi
}

mkdir "$work/src" "$work/sdk"
tar xf "$SOURCE" -C "$work/src" --strip-components=1
patch --quiet --no-backup-if-mismatch -p1 -d "$work/src" <"$PATCH"
cp -rL "$SDK"/* "$work/sdk/"
chmod -R u+w "$work/sdk"
cp -L "$SUPPORT" "$work/sdk/lib/libtermcap.a"
module=
for library in $MODULE; do module="$module $root/$library"; done
mkdir "$work/sdk/include/emacs9"
cp -rL "$(dirname "$HEADER")"/* "$work/sdk/include/emacs9/"
export PATH="$work/sdk/bin:/usr/bin:/bin" LC_ALL=C

cd "$work/src"
# A terminal and a window, and no libraries. configure cannot link with ours, which needs Emacs too.
run ./configure --build=x86_64-pc-linux-gnu --host=x86_64-unknown-linux-musl --prefix="$TOP" \
	CC=plan9-cc AR=llvm-ar RANLIB=llvm-ranlib PKG_CONFIG=false CFLAGS='-O2 -g0' --without-all --with-threads --with-modules --without-x --with-toolkit-scroll-bars emacs_cv_tputs_lib=-ltermcap
# configure believes that this is Linux. What it found out is right, but Lisp should know better.
sed -i -e 's/^\(#define EMACS_CONFIGURATION\) .*/\1 "x86_64-pc-plan9"/' \
	-e 's/^\(#define SYSTEM_TYPE\) .*/\1 "plan9"/' src/config.h
sed -e "s|^\(#define PATH_\(DUMP\)\{0,1\}LOADSEARCH\) .*|\1 \"$TOP/lisp\"|" \
	-e 's|^\(#define PATH_REL_LOADSEARCH\) .*|\1 ""|' \
	-e "s|^\(#define PATH_SITELOADSEARCH\) .*|\1 \"$TOP/site-lisp\"|" \
	-e "s|^\(#define PATH_EXEC\) .*|\1 \"$TOP/bin\"|" \
	-e "s|^\(#define PATH_D[AO][TC]A*\) .*|\1 \"$TOP/etc\"|" \
	-e "s|^\(#define PATH_INFO\) .*|\1 \"$TOP/info\"|" \
	-e 's|^\(#define PATH_GAME\) .*|\1 ((char const *) 0)|' src/epaths.in >src/epaths.h
run make -j"$JOBS" -C lib
# These run here. What configure found out about musl is true enough of this computer's C library.
host="cc -O1 -w -Drpl_free=free -Isrc -Ilib"
run $host -o lib-src/make-docfile lib-src/make-docfile.c
run $host -o lib-src/make-fingerprint lib-src/make-fingerprint.c lib/sha256.c lib/fingerprint.c lib/getopt.c lib/getopt1.c
# configure was not to see these headers, or it would take this for Haiku. There is no C++ to link.
run make -j"$JOBS" -C src HAVE_BE_APP=no LIBMODULES="$module" CPPFLAGS="-isystem $work/sdk/include/emacs9" temacs ../etc/DOC
run make -j"$JOBS" -C lib-src etags ebrowse emacsclient hexl

mkdir -p "$out/bin" "$out/fonts" "$out/site-lisp"
cd "$root"
cp -L $LISP "$work/src/lisp/"
cp -L $FONTS "$out/fonts/"
cp -L "$LAUNCHER" "$out/bin/emacs"
cd "$work/src"
find lisp etc \( -name 'ChangeLog*' -o -name Makefile.in -o -name '*.svg' -o -name '*.png' \) -type f -exec rm -f {} +
cp -R lisp etc info "$out/"
cp COPYING "$out/"
# Ghostel looks here for its module, by this name. The module itself is in Emacs: see src/dynlib.c.
mkdir "$out/modules"
echo 'It is in the program.' >"$out/modules/ghostel-module.so"
cp -L "$root/$MODULE_VERSION" "$out/modules/ghostel-module.version"
# As Emacs' own installation has it, so that folders in site-lisp are found.
cat >"$out/site-lisp/subdirs.el" <<'END'
(if (fboundp 'normal-top-level-add-subdirs-to-load-path)
    (normal-top-level-add-subdirs-to-load-path))
END
program() {
	llvm-strip "$1" -o "$work/program"
	"$root/$ELF2AOUT" "$work/program" "$2"
	chmod +x "$2"
}
program src/temacs "$out/temacs"
for tool in etags ebrowse emacsclient hexl; do program "lib-src/$tool" "$out/bin/$tool"; done
cp -L "$root/$CONSOLE" "$out/bin/emacs-console"
chmod -R u+w,a+rX "$out"
chmod +x "$out/bin/emacs" "$out/bin/emacs-console"
