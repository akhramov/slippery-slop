#!/bin/sh
# A C or C++ compiler for 9front, by the name it is called with. Links to ELF: see elf2aout.
sdk=$(dirname "$(readlink -f "$0")")/..
case $0 in *++) driver=clang++ ;; *) driver=clang ;; esac

link=yes
for arg; do
	case $arg in
	-c | -S | -E | -M | -MM | -fsyntax-only | -v | -V | --version | -dumpversion | -dumpmachine | -print-* | --print-*) link=no ;;
	esac
	shift
	case $arg in
	# Programs are at a fixed address.
	-pie | -Wl,-pie | -static-pie) ;;
	*) set -- "$@" "$arg" ;;
	esac
done
[ $# = 0 ] && link=no

cxx=
if [ $driver = clang++ ]; then
	# Nothing is exported from a static program, and Mozilla hides what the headers would export.
	cxx="-D_LIBCPP_DISABLE_VISIBILITY_ANNOTATIONS -isystem $sdk/include/c++ -isystem $sdk/include/c++detail -isystem $sdk/include/c++abi"
fi
set -- --target=x86_64-unknown-linux-musl --sysroot=/dev/null -nostdlibinc $cxx \
	-isystem "$sdk/include/linux" -isystem "$sdk/include/musl" -resource-dir="$sdk/lib/clang" \
	-Wno-unused-command-line-argument "$@" \
	-fno-pic -fno-pie -fno-stack-protector -mno-red-zone -femulated-tls
if [ $link = yes ]; then
	set -- "$@" -fuse-ld=lld -static -nostdlib -L"$sdk/lib" -Wl,-T,"$sdk/lib/plan9.ld" \
		-Wl,-z,norelro -Wl,--build-id=none \
		-Wl,--whole-archive -lfirefox9cxx -Wl,--no-whole-archive \
		-Wl,--start-group -lc++ -lc++abi -lunwind -lc -lclang_rt -Wl,--end-group
fi
exec "$sdk/bin/$driver" "$@"
