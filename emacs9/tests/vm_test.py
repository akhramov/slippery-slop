"""Tries Emacs in a 9front VM. The image, Emacs' folder and the tests come from Bazel.

Copyright (C) 2027 Artem Khramov. Part of emacs9, GNU Emacs for 9front.
SPDX-License-Identifier: GPL-3.0-or-later
"""

import contextlib, io, os, sys

from burrow import vm

TOP = "/sys/lib/emacs9"
START = f"mkdir -p {TOP} && bind -c /n/files/emacs9 {TOP}"

# What is done, and what Emacs says of it.
WINDOW = [
    ("until ready", "ready haiku"),
    ("key alt-x", None),
    ("wait 0.5", None),
    ("type say-hello", None),
    ("key ctrl-g", None),
    ("wait 0.5", None),
    ("type some words", None),
    ("key f2", "line <some words>"),
    ("key ctrl-a", None),
    ("key ctrl-k", None),
    ("wait 0.5", None),
    ("key f4", "snarf <some words>"),
    ("wait 1", None),
    ("key f8", "yanked"),
    ("until yanked", None),
    ("key f2", "line <from rio>"),
    ("key f3", "size 1016x760 of 1 focus t"),
    ("key ctrl-x", None),
    ("type 52", None),
    ("wait 1", None),
    ("key f3", "size 1016x760 of 2 focus t"),
    ("key ctrl-x", None),
    ("type 50", None),
    ("wait 1", None),
    ("key f5", None),
    ("wait 1", None),
    ("key down", None),
    ("key ret", "dialog yes"),
    ("until dialog", None),
    ("key f7", None),
    ("until loop", None),
    ("wait 1", None),
    ("key ctrl-g", "stopped"),
    ("until stopped", None),
    # Options, Highlight Matching Parentheses.
    ("move 115 16", None),
    ("press 1", None),
    ("wait 1", None),
    ("move 130 60", None),
    ("press 0", "parentheses nil"),
    ("until parentheses", None),
    ("key f10", "text from 0"),
    ("until text from", None),
    ("key ctrl-x", None),
    ("key ctrl-f", None),
    ("wait 0.5", None),
    ("key ctrl-a", None),
    ("key ctrl-k", None),
    (f"type {TOP}/lisp/simple.el", None),
    ("key ret", None),
    ("wait 1", None),
    ("move 300 300", None),
    ("wheel -3", None),
    ("wait 1", None),
    ("key f6", "size 692x492 of 1 focus t"),
    ("until size 692", None),
]

# The same with -nw.
TERMINAL = [
    ("until ready", "ready nil"),
    ("type some words", None),
    ("key f2", "line <some words>"),
    ("key esc", None),
    ("key b", None),
    ("key ctrl-k", None),
    ("key f2", "line <some >"),
    ("key f3", "size 125x47 of 1"),
    ("key f7", None),
    ("until loop", None),
    ("wait 1", None),
    ("key ctrl-g", "stopped"),
    ("until stopped", None),
    ("key f6", "size 85x30 of 1"),
    ("until size 85x30", None),
    ("key ctrl-x", None),
    ("key ctrl-c", None),
    ("wait 0.5", None),
]


def batch(emacs, test):
    files = [emacs, test]
    return ["--net", "--files", *files, "--run", START, f"{TOP}/emacs -Q -batch -l /n/files/batch.el >[2=1]"], ["PASS"]


def window(emacs, test):
    return steps(emacs, test, f"{TOP}/bin/emacs -Q -l /n/files/window.el", WINDOW)


def terminal(emacs, test):
    return steps(emacs, test, f"vt -x {TOP}/bin/emacs -nw -Q -l /n/files/window.el", TERMINAL)


def steps(emacs, test, command, steps):
    todo = [step for step, _ in steps]
    if folder := os.environ.get("TEST_UNDECLARED_OUTPUTS_DIR"):
        todo.append(f"shot {folder}/window.png")
    options = ["--files", emacs, test, "--run", START, "--window", command, "--do", *todo]
    return options, [said for _, said in steps if said]


def main():
    which, image, emacs, test = sys.argv[1:]
    options, expected = {"batch": batch, "terminal": terminal, "window": window}[which](os.path.abspath(emacs), os.path.abspath(test))
    said = io.StringIO()
    with contextlib.redirect_stdout(said):
        failed = vm.main([image, "--timeout", "40", *options])
    said = said.getvalue()
    print(said)
    missing = [it for it in expected if it not in said]
    for it in missing:
        print(f"Emacs did not say: {it}")
    return bool(failed or missing or "FAIL" in said)


if __name__ == "__main__":
    sys.exit(main())
