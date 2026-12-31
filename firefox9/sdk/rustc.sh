#!/bin/sh
# The rustc of $RUST, which makes code for 9front when asked for Linux with musl. The standard library
# there has to be built the same way: see //firefox9/rust.
sdk=$(dirname "$(readlink -f "$0")")/..
case " $* " in
*" --target x86_64-unknown-linux-musl "* | *" --target=x86_64-unknown-linux-musl "*)
	export RUSTC_BOOTSTRAP=1
	set -- "$@" -Ztls-model=emulated -Crelocation-model=static -Cno-redzone=yes \
		-Cforce-unwind-tables=yes -Clinker="$sdk/bin/plan9-cc" -Clink-self-contained=no
	;;
esac
exec "$RUST/bin/rustc" "$@"
