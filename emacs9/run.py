"""Opens Emacs in a 9front VM on this computer.

    aspect run //emacs9:run -- [--files FILE...] [OPTION of vm.py...]

Files are in /n/files there. Nothing in the VM is kept.

Copyright (C) 2027 Artem Khramov. Part of emacs9, GNU Emacs for 9front.
SPDX-License-Identifier: GPL-3.0-or-later
"""

import os, sys

from burrow import vm

TOP = "/sys/lib/emacs9"


def main():
    image, emacs, *options = sys.argv[1:]
    if options[:1] in (["-h"], ["--help"]):
        print(__doc__)
        return 0
    files = [os.path.abspath(emacs)]
    if "--files" in options:
        options[options.index("--files") + 1:options.index("--files") + 1] = files
    else:
        options = ["--files", *files, *options]
    return vm.main([image, "--net", "--show", "--size", "1280x800", *options,
                    "--run", f"mkdir -p {TOP} && bind -c /n/files/emacs9 {TOP} && bind -a {TOP}/bin /bin",
                    "--window", "cd /n/files; emacs"])


if __name__ == "__main__":
    sys.exit(main())
