#!/bin/sh
# Part of emacs9, GNU Emacs for 9front.
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds the native module of ghostel, which is Ghostty's terminal, as a library for Emacs to have in it.
# BUILD.bazel sets the variables. PACKAGES are HASH=ARCHIVE, by the names under which Zig looks for them.
set -eu
root=$PWD
work=$(mktemp -d "$root/work.XXXXXX")
unpack() {
	mkdir -p "$2"
	tar xf "$1" -C "$2" --strip-components=1
}
unpack "$SOURCE" "$work/ghostel"
unpack "$GHOSTTY" "$work/libghostty-vt"
for package in $PACKAGES; do
	unpack "${package#*=}" "$work/ghostel/zig-pkg/${package%%=*}"
done
patch --quiet --no-backup-if-mismatch -p1 -d "$work/ghostel" <"$PATCH"
cp -L $REPLACED "$work/ghostel/src/"
zig=$root/$ZIG
cd "$work/ghostel"
if ! ZIG_GLOBAL_CACHE_DIR="$work/cache" "$zig" build --prefix "$work/out" -Dtarget=x86_64-linux-musl \
	-Doptimize=ReleaseFast -Dcpu=baseline >"$work/log" 2>&1; then
	tail -40 "$work/log" >&2
	exit 1
fi
cp "$work/out/ghostel-module.so" "$root/$OUT"
# Of all that is in the library, besides ghostel itself, which is under Emacs' own license. stb is in the
# public domain.
for of in "Ghostty:$work/libghostty-vt/LICENSE" "uucode:$(ls -d zig-pkg/uucode-*)/LICENSE.md" \
	"Unicode, for uucode:$(ls -d zig-pkg/uucode-*)/licenses/LICENSE_unicode" \
	"Bjoern Hoehrmann, for uucode:$(ls -d zig-pkg/uucode-*)/licenses/LICENSE_Bjoern_Hoehrmann" \
	"Wuffs:$(ls -d zig-pkg/N-V-*)/LICENSE-MIT" "Zig:$(dirname "$zig")/LICENSE"; do
	printf '%s\n\n' "== ${of%%:*}"
	cat "${of#*:}"
	echo
done >"$root/$LICENSES"
cp "$work/out/ghostel-module.version" "$root/$VERSION"
