"""Opens Firefox in a 9front VM on this computer's whole screen.

    aspect run //firefox9:run -- [URL] [OPTION of vm.py...]

--no-full-screen makes it a window, and --size 1920x1200 has fewer pixels to draw.
"""

import glob, os, sys

from firefox9 import vm


def screen():
    """The size of the first screen that is on."""
    for card in sorted(glob.glob("/sys/class/drm/card*-*")):
        with open(f"{card}/enabled") as enabled, open(f"{card}/modes") as modes:
            if enabled.read().strip() == "enabled" and (mode := modes.readline().strip()):
                return mode
    return "1024x768"


def main():
    image, firefox, *options = sys.argv[1:]
    if options[:1] in (["-h"], ["--help"]):
        print(__doc__)
        return 0
    url = "https://9front.org"
    if options and not options[0].startswith("-"):
        url = options.pop(0)
    options = [image, "--files", firefox, "--net", "--show", "--full-screen", "--size", screen(), *options]
    width = int(vm.arguments(options).size.split("x")[0])
    # Text would be tiny otherwise.
    settings = f'user_pref("layout.css.devPixelsPerPx", "{max(1, width / 1920):.2f}");'
    zone = os.path.realpath("/etc/localtime").partition("/zoneinfo/")[2] or "UTC"
    return vm.main([*options, "--window", f"mkdir -p /tmp/profile; echo {vm.quote(settings)} >/tmp/profile/user.js; "
                    f"TZ={vm.quote(zone)} /n/files/firefox/firefox --no-remote --profile /tmp/profile {vm.quote(url)}"])


if __name__ == "__main__":
    sys.exit(main())
