# Burrow

A web browser for [9front](https://9front.org), in a window in rio. It is Mozilla's open source code, that of
Firefox ESR 153, with [our changes](patches) and a part for rio. Burrow is not officially associated with
Mozilla or its products, which is also why it has [a name of its own](https://www.mozilla.org/foundation/trademarks/policy/).

It is an experiment, not something to use every day: it has only been tried in QEMU, for a few minutes at a
time, and it has no sandbox.

![Burrow in rio](burrow.png)

| Part | State |
| --- | --- |
| C++ exceptions, threads, thread-local variables, Rust | Work, with musl, libc++ and Rust's own standard library |
| SpiderMonkey's shell | Works with the JIT and WebAssembly: 17 of 9189 `jit-test`s failed |
| Drawing and input in rio | Work |
| The browser | Works with its usual processes for tabs, the JIT, HTTPS and HTTP/3: Wikipedia, GitHub, BBC News and OpenStreetMap |
| Video and sound | VP9 and Opus play without gaps, through `/dev/audio`. YouTube stops after half a minute, as Firefox on Linux did there too when it was new and not signed in |
| Clipboard, downloads, menus | Work. Files to open or save are chosen by typing the path, as rio has no dialog for them |
| Missing | WebGL, printing, drag and drop, microphones, pictures in the clipboard. Times are in UTC, unless `TZ` is set, as in `TZ=Europe/Oslo` |

Our own code is in Rust. Exceptions are the thin C++ classes in `browser/plan9` that Gecko wants others
to derive from its own, and the patches to Mozilla's files.

## Memory

What we measured in release 11952, and what it means for a replacement of `mmap`:

- A 150 MB program loads in under a second.
- `segattach` and `segfree` take lengths as 32 bits. `segbrk` does not, and grows a segment to 64 GB.
- Only pages that are touched take memory. `segfree` gives them back, and they read as zero afterwards.
- A segment attached after `rfork(RFMEM)` is missing in the other processes, but growth of an older one is
  shared. So there has to be one segment from before the first thread, with everything inside it.
- Five more segments fit in a process.
- No replacement for `mprotect` has been found, so there are no guard pages.
- A program can run code that it has just generated, after `segflush`. The JIT needs that.

## System calls

`libc` is musl, compiled again so that its system calls go to our crate in `libc/src`, which makes them
Plan 9's.

- Everything has to be compiled with `-femulated-tls`: 9front does not keep the `%fs` register for a
  process. Compiled code that uses it, or makes Linux system calls, crashes.
- Threads are processes that share memory. `main` runs on a stack that they can see too.
- `mprotect` does nothing and says that it worked, but for making code executable. That makes all of the
  heap executable.
- Unix sockets, pipes, `epoll`, shared memory and the like are our own, in memory that a program shares with
  its children. TCP and UDP are `/net`'s, and names are looked up by `/net/dns`.
- TCP cannot be closed in one direction only, and file locks always succeed.
- Programs have signals of their own and timers only if they call `__p9_signals`, as [Emacs](../emacs9) does.
  Then `vt`'s console is a terminal with `termios` and a size.
- If a program crashes, it prints where. With `P9STACK` set it prints the callers too.

## Rust

Everything is built by `rules_rust`. `rust` has its toolchain for 9front: the stable compiler that Mozilla
uses for Firefox ESR 153, and the standard library built again with `-Ztls-model=emulated`. For the
compiler, 9front is Linux with musl.

## Building

    aspect build //burrow

`aspect` is [Aspect's command](https://aspect.build/docs/cli) around Bazel; `bazel` takes the same
arguments. The result is `bazel-bin/burrow/burrow`, a folder with the program and what it needs, most of
which is in two archives. That took 21 to 26 minutes here.

The smaller programs, and SpiderMonkey's shell, are built for 9front if the platform says so:

    aspect build --platforms=//burrow:plan9_amd64 //burrow/...
    aspect build --platforms=//burrow:plan9_amd64 //burrow/browser:js

Do not use `--platforms` for the browser: to Bazel that is another build, which takes as long again.

Clang comes from [hermetic-llvm](https://github.com/hermeticbuild/hermetic-llvm) and is told that it
builds for Linux with musl. `plan9.ld` puts the parts of the program where 9front's kernel loads them,
and `elf2aout` changes the file format.

`browser/mozilla.sh` unpacks Firefox's source, applies `patches`, adds `browser/plan9` as `widget/plan9` and
`browser/branding`, and runs Mozilla's own build system with the compilers of `sdk`. Any change builds all
of it again, so for work on Firefox itself its own `mach build` in an unpacked source is better.

Everything is fetched with a checksum, except what is taken from the system: gcc for programs that run
during the build, binutils, make, m4, perl, patch, pkg-config, unzip and the like.

## Running

This opens Burrow on this computer's whole screen, in a VM, until that is closed. It needs QEMU with KVM.
Bazel fetches 9front, and builds Burrow if that has not been done:

    aspect run //burrow:run -- https://9front.org

Ctrl+Alt+F leaves the full screen. `--no-full-screen` after the address makes it a window from the start, and
`--size 1920x1200` has fewer pixels to draw. What is typed before rio starts is ignored.

`//burrow:vm` runs anything else there, and `--help` has the options. These are tests:

    aspect run //burrow:vm -- --files bazel-bin/burrow/libc/probe.aout --run probe
    aspect run //burrow:vm -- --files bazel-bin/burrow/rust/rustprobe.aout --run rustprobe
    aspect run //burrow:vm -- --files bazel-bin/burrow/browser/rio_test.aout \
        --window rio_test --do 'until drawn' 'move 300 250' click 'shot rio.png' 'type q'
    aspect run //burrow:vm -- --files bazel-bin/burrow/browser/js page.js \
        --run '/n/files/js/js /n/files/page.js'
    aspect run //burrow:vm -- --files bazel-bin/burrow/burrow page.html \
        --run 'cd /n/files/burrow' 'mkdir /tmp/profile' \
        'HOME=/tmp MOZ_FORCE_DISABLE_E10S=1 ./burrow --headless --no-remote --profile /tmp/profile --screenshot /tmp/page.png file:///n/files/page.html' \
        --fetch /tmp/page.png

`vm` is its source, a crate that `//emacs9` uses too, and `aspect test //burrow:vm_test` tries the parts that
need no VM.

This builds SpiderMonkey's shell and runs its `jit-test`s, or only those in the given folders. What failed is
listed in `failed.txt`:

    aspect run //burrow/js:jittests -- --out /tmp/jittests basic wasm/gc

## Releases

A tag like `burrow-153.9.0-1`, Mozilla's version and our count, makes
[GitHub](../.github/workflows/release.yml) build `//burrow:release`, open a page with it in 9front and publish
it as a pre-release. Pull requests that change Burrow do all that but the publishing. What is in the archive
besides the browser, and what the release says, is in `release`.
