#!/bin/sh
# Cargo's RUSTC_WRAPPER for building the standard library to be used by others.
rustc=$1
shift
case " $* " in
# Of its crates only panic_abort has to be built to abort, which Cargo cannot be told.
*" --crate-name panic_abort "*) set -- "$@" -Cpanic=abort ;;
esac
case " $* " in
# Mozilla optimizes when linking, for which it needs the bitcode.
*" --target x86_64-unknown-linux-musl "*) set -- "$@" -Cembed-bitcode=yes ;;
esac
exec "$rustc" "$@"
