# emacs9

[GNU Emacs](https://www.gnu.org/software/emacs/) 31.1 for [9front](https://9front.org), in a window in rio or
in `vt`. It is an unofficial port, which the GNU project and the Free Software Foundation have nothing to do
with.

![Emacs in rio](emacs9.png)

**An AI wrote it.** Emacs takes no contributions made so, and nothing here is meant for it: please send none
of it there, and do not report this port's faults to Emacs' developers.

It is an experiment that has only been tried in QEMU.

| Part | State |
| --- | --- |
| Files, Dired, programs, `M-x shell`, `compile`, `grep`, the network, byte compilation, manuals | Work |
| The window | Works: fonts, colours, menus, tool bar, scroll bars, tooltips, dialogs, child frames |
| In `vt -x`, with `-nw` | Works, with 8 colours |
| Clipboard | It is rio's snarf |
| Frames | All are in the one window of rio, each over the others: `C-x 5 o` goes to the next |
| HTTPS, packages from ELPA and MELPA | Work, but **nobody checks the certificates**: see below |
| [Ghostel](https://github.com/dakra/ghostel), a terminal with Ghostty's engine | Works: install it, and `M-x ghostel` |
| Missing | Native modules but Ghostel's, pictures but XBM, PBM and XPM, native compilation, tree-sitter, subprocesses on a pseudo-terminal, Haiku's dialogs for files and fonts, for which Emacs asks in the minibuffer, and shaping, so that Indic scripts and joined Arabic are not right |

Alt is Meta in the window. 9front's compose key is Alt too, and still works when it is tapped rather than
held. In `vt`, Meta is Esc.

TLS comes from 9front's `tlsclient`, which encrypts but does not check who is at the other end, like all of
9front. Whoever controls the network can thus change a package on its way, and packages are programs.
Packages from GNU's archives are also signed, but Emacs only checks that with GnuPG, which 9front does not
have.

9front's git is another program than Linux's, in the folder `/bin/git`, so Magit and `vc-git` do not work.
Packages that run shell commands often want a Unix shell, while the shell here is `rc`.
`(setq shell-file-name "/bin/ape/sh")` may help them.

9front cannot load native modules, so Ghostel's is built into Emacs. It is version 0.70.0. Should a later
Ghostel say that the module is too old, emacs9 has to be built with a newer one. Programs in its terminal see
`emacs-console` as their `/dev/cons`. While a line is typed, Backspace, `C-w` and `C-u` erase, `C-c C-c`
interrupts and `C-d` ends the file. rc has no history, and does not complete names.

More fonts, as `.ttf` or `.otf`, go to `$home/lib/font/emacs`.

## How it works

Emacs is compiled for Linux with musl, whose system calls [Burrow's `libc`](../burrow/README.md#system-calls)
makes Plan 9's.

There was no need for window code of our own in C. Emacs' port to Haiku is C that calls a small C++ library
for all that is Haiku's. Here that C is used as it is, and the library is written again in Rust, in
[`support`](support), which draws in rio's window. To Lisp, `system-type` is `plan9`, but
`window-system` is `haiku`.

Emacs loads its Lisp once when it is built and writes `emacs.pdmp`, from which it then starts. Only the
program itself can do that, so Bazel starts it in a 9front VM.

| | |
| --- | --- |
| `9front.patch` | What is changed in Emacs |
| `support` | What stands for Haiku's library, and for termcap: windows, menus, fonts, drawing, keys |
| `include` | The little of Haiku's headers that Emacs' C wants |
| `lisp/plan9.el` | Other defaults, loaded before the dump |
| `console` | The terminal for programs in Ghostel, as 9front has no pseudo-terminals |
| `ghostel` | How Bazel builds Ghostel's native module, with `rules_zig`, from sources that are fetched |
| `build.sh`, `dump.sh`, `emacs9.bzl` | How it is built |

## Building

On Linux on x86-64, with a C compiler, make, QEMU and KVM:

    aspect build //emacs9
    aspect run //emacs9:run

The first makes the folder `bazel-bin/emacs9/emacs9`, and the second opens it in a VM. Its files can be
given: `-- --files notes.txt`, and so can a configuration: `-- --config ~/.emacs.d`. For a real 9front there is an archive:

    aspect build //emacs9:release

Unpack `bazel-bin/emacs9/emacs9-amd64.tgz` in `/sys/lib`, as Emacs has to be at `/sys/lib/emacs9`, and add
its commands to `/bin`, best in `$home/lib/profile`:

    cd /sys/lib && tar xzf emacs9-amd64.tgz
    bind -a /sys/lib/emacs9/bin /bin

Tests: the first two need no VM.

    aspect test //emacs9:support_test //emacs9:console_test
    aspect test //emacs9:batch_test //emacs9:window_test //emacs9:terminal_test

## Licence

This folder is under the GNU General Public License, version 3 or later, as Emacs is: see
[`COPYING`](COPYING). That holds for the program built from it as a whole. Nothing from here may be copied to
the other folders, which are not under the GPL. They can be used from here: Burrow's `libc`, and its crate for
rio, which is under the Mozilla Public License 2.0.
