#!/bin/sh
# Builds js or Firefox in a folder of its own. mozilla.bzl sets the variables.
set -eu
root=$PWD
work=$root/work
rm -rf "$work"
mkdir -p "$work/src" "$work/home" "$work/state" "$work/rust/lib/rustlib"

echo "Unpacking Firefox" >&2
tar xf "$SOURCE" -C "$work/src" --strip-components=1
for patch in "$PATCHES"/*.patch; do
	patch --quiet --no-backup-if-mismatch -p1 -d "$work/src" <"$patch"
done
for file in $WIDGET; do
	to=$work/src/widget/plan9/${file#*browser/plan9/}
	mkdir -p "$(dirname "$to")"
	cp -L "$file" "$to"
done

# The name and the pictures: see https://www.mozilla.org/foundation/trademarks/policy/.
if [ "$PROJECT" = browser ]; then
	cp -r "$work/src/browser/branding/unofficial" "$work/src/browser/branding/burrow"
	for file in $BRANDING; do
		cp -L "$file" "$work/src/browser/branding/burrow/${file#*browser/branding/}"
	done
	cd "$work/src"
	cat browser/branding/burrow/pref/burrow.js >>browser/app/profile/firefox.js
	logos=browser/branding/burrow/content
	# Firefox's logos, and the fox, which is called Kit.
	for file in $(find browser/base/content browser/components browser/extensions/newtab/data browser/themes/shared devtools/client/themes toolkit/components toolkit/themes/shared \
		-name '*fox*.svg' -o -name 'kit*.svg' -o -name '*-kit-*.svg' -o -name kit.png -o -path '*aboutlogins*/intro-illustration.svg' \
		-o -name no-connection.svg -o -name security-error.svg -o -name fxa-logo.svg -o -name splash-logo.svg -o -name mr-rtamo-background-image.svg \
		-o -name mr-settodefault.svg -o -name mr-gratitude.svg -o -name person-typing.svg -o -name device-migration.svg -o -name desktop-to-mobile-banner.svg \
		-o -name history-empty.svg -o -name 'synced-tabs-e*.svg'); do
		case $file in
		*/firefox-view.svg | */fox-tail.svg | *wallpaper*) continue ;;
		*/avatar-fox*.svg | */window-firefox.svg | */sidebar/firefox.svg | */browsers/firefox.svg | *-firefox-logo.svg) new=symbol.svg ;;
		*.png) new=about-logo.png ;;
		*) new=about-logo.svg ;;
		esac
		cp "$logos/$new" "$file"
	done
	cd "$root"
fi

# Rust finds its libraries from where it really is, so it has to be copied to be given more of them.
sysroot=${CARGO%/bin/cargo}
target=$work/rust/lib/rustlib/x86_64-unknown-linux-musl/lib
mkdir -p "$target"
cp -rL "$sysroot/bin" "$work/rust/"
cp -L "$sysroot"/lib/lib* "$work/rust/lib/"
cp -rL "$sysroot/lib/rustlib/x86_64-unknown-linux-gnu" "$work/rust/lib/rustlib/"
cp -L "$RUST_STD"/*.rlib "$target/"

export SDK="$root/$SDK" RUST="$work/rust" LIBCLANG="$root/$LIBCLANG" CBINDGEN="$root/$TOOLS/cbindgen"
export LD_LIBRARY_PATH="$LIBCLANG" MOZCONFIG="$root/$MOZCONFIG" MOZ_OBJDIR="$work/obj"
# The system has gcc for programs that run during the build, make, m4, perl and the usual tools.
export PATH="$root/$TOOLS:$(dirname "$root/$PYTHON"):$work/rust/bin:/usr/bin:/bin"
export HOME="$work/home" CARGO_HOME="$work/home/cargo" MOZBUILD_STATE_PATH="$work/state"
export MACH_BUILD_PYTHON_NATIVE_PACKAGE_SOURCE=none MACH_NO_TERMINAL_FOOTER=1 MACH_NO_WRITE_TIMES=1
export DISABLE_TELEMETRY=1

run() {
	if ! "$@" >>"$work/log" 2>&1; then
		grep -E 'error: |ERROR: |\*\*\* ' "$work/log" | head -40 >&2
		tail -40 "$work/log" >&2
		exit 1
	fi
}

# The program is linked, but 9front wants another format.
program() {
	"$SDK/bin/llvm-strip" "$work/obj/dist/bin/$1" -o "$work/$1.elf"
	"$root/$ELF2AOUT" "$work/$1.elf" "$out/$1"
	chmod +x "$out/$1"
}

out=$root/$OUT
mkdir -p "$out"
cd "$work/src"
# A compiler takes up to 2 GB at times, and GitHub's computers have four processors and 16 GB.
memory=$(($(awk '/^MemAvailable/ { print $2 }' /proc/meminfo) / 2097152))
for most in "$(nproc)" "$memory"; do
	[ "$JOBS" -le "$most" ] || JOBS=$most
done
[ "$JOBS" -ge 1 ] || JOBS=1
run python3 ./mach --no-interactive build "-j$JOBS"
if [ "$PROJECT" = browser ]; then
	# Most files go into two archives, omni.ja and browser/omni.ja. Shared libraries are missing, since
	# all of them are in the program, but nothing else may be.
	run make -C "$work/obj/browser/installer" stage-package MOZ_PKG_FATAL_WARNINGS=0
	if grep 'Missing file' "$work/log" | grep -vE '\.so$|/dependentlibs\.list$' >&2; then
		exit 1
	fi
	cd "$work/obj/dist/burrow"
	# Another copy of the program, programs that cannot run on 9front yet, and what is for updates.
	rm -rf burrow burrow-bin plugin-container pingsender gmp-clearkey precomplete removed-files
	cp -rL . "$out/"
	cd "$root"
	mkdir -p "$out/fonts"
	cp -L $FONTS "$out/fonts/"
	cp "$work/src/browser/fonts/TwemojiMozilla.ttf" "$out/fonts/"
	program burrow
else
	program js
fi
