#!/usr/bin/env python3
"""Runs programs in a 9front VM and prints what they say.

    aspect run //burrow:vm -- [--files FILE...] [--run COMMAND...] [--fetch PATH... --to DIR] [--timeout SECONDS]
                               [--window COMMAND --do STEP...] [--audio FILE.wav] [--show]

The image is not changed. The files, or folders in /n/files, are on the path of the commands, which rc runs one by one.
Afterwards the paths to fetch are copied out of the VM. At last a command runs in a window that
fills the screen in rio, while these steps are taken: "wait SECONDS", "until TEXT" (in what the
command prints, for at most --timeout), "move X Y", "press BUTTONS", "click", "wheel STEPS", "type TEXT",
"key QEMU-NAME", "run COMMAND" (in a shell beside rio) and "shot FILE.png".
"""

import argparse, codecs, datetime, io, os, re, socket, struct, subprocess, sys, tarfile, tempfile, threading, time, zoneinfo

KEYS = {" ": "spc", "=": "equal", "\n": "ret", "/": "slash", ".": "dot", "-": "minus", "!": "shift-1", ":": "shift-semicolon",
        ";": "semicolon", ",": "comma", "_": "shift-minus", "?": "shift-slash",
        "(": "shift-9", ")": "shift-0", "'": "apostrophe", '"': "shift-apostrophe", "*": "shift-8", "+": "shift-equal"}
SIZE = "1024x768"


class Console:
    """Reads all the time: a program that writes to the serial line stops when nobody does."""

    def __init__(self, path, log):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.connect(path)
        self.log, self.seen, self.at = log, "", 0
        self.more, self.ended = threading.Condition(), False
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        decoder = codecs.getincrementaldecoder("utf-8")("replace")
        while True:
            try:
                data = self.s.recv(65536)
            except OSError:
                data = b""
            text = decoder.decode(data).replace("\r", "")
            with self.more:
                self.seen += text
                self.ended = not data
                self.more.notify_all()
            if not data:
                return
            self.log.write(text)
            self.log.flush()

    def wait(self, pattern, seconds):
        """Waits for the pattern in what has not been matched yet and returns the match."""
        end = time.time() + seconds
        pattern = re.compile(pattern)
        with self.more:
            while not (m := pattern.search(self.seen, self.at)):
                if self.ended:
                    raise EOFError(f"the VM stopped; the console ends with:\n{self.seen[-1500:]}")
                left = end - time.time()
                if left <= 0:
                    raise TimeoutError(f"no {pattern.pattern!r} in {seconds} s; the console ends with:\n{self.seen[-1500:]}")
                self.more.wait(left)
            self.at = m.end()
            return m

    def send(self, text):
        self.s.sendall(text.encode())


def display_firmware(width, height, to):
    """QEMU's own, which has a list of sizes, with one of them replaced by this."""
    with open("/usr/share/qemu/vgabios-stdvga.bin", "rb") as f:
        rom = bytearray(f.read())
    old, new = struct.pack("<HHB", 3840, 2160, 32), struct.pack("<HHB", width, height, 32)
    if new not in rom:
        if rom.count(old) != 1:
            raise RuntimeError("QEMU's display firmware is not as expected, so --size has to be one that it knows")
        rom = rom.replace(old, new)
        # All of its bytes add up to 0.
        size = rom[2] * 512
        rom[size - 1] = (rom[size - 1] - sum(rom[:size])) & 255
    with open(to, "wb") as f:
        f.write(rom)


def quote(word):
    """For rc."""
    return "'" + word.replace("'", "''") + "'"


def arguments(words):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("image", help="comes from Bazel")
    p.add_argument("--files", nargs="*", default=[])
    p.add_argument("--run", nargs="*", default=[])
    p.add_argument("--fetch", nargs="*", default=[])
    p.add_argument("--to", default=".")
    p.add_argument("--window")
    p.add_argument("--do", nargs="*", default=[])
    p.add_argument("--net", action="store_true", help="a network, in which this computer is 10.0.2.2")
    p.add_argument("--audio", metavar="FILE.wav", help="a sound card that plays into this file")
    p.add_argument("--show", action=argparse.BooleanOptionalAction, help="show the screen, play the sound, and leave the VM to you after the steps")
    p.add_argument("--size", default=SIZE, metavar="WIDTHxHEIGHT", help="of the screen")
    p.add_argument("--full-screen", action=argparse.BooleanOptionalAction, help="with --show")
    p.add_argument("--timeout", type=float, default=60, help="for each command")
    p.add_argument("--memory", default="4G")
    p.add_argument("--log", default=os.devnull, help="where to write the whole console")
    return p.parse_args(words)


def main(words=None):
    a = arguments(words)
    # Bazel runs this in a folder of its own, but other paths are relative to where the user is.
    a.image, given = os.path.abspath(a.image), [os.path.abspath(f) for f in a.files]
    if there := os.environ.get("BUILD_WORKING_DIRECTORY"):
        os.chdir(there)
    a.files = [f if os.path.exists(f) else os.path.abspath(g) for f, g in zip(given, a.files)]

    with tempfile.TemporaryDirectory() as tmp, open(a.log, "w") as log:
        disk = f"{tmp}/files.img"
        with tarfile.open(disk, "w", format=tarfile.USTAR_FORMAT) as t:
            for f in a.files:
                if os.path.isdir(f):
                    # Firefox's own folder has links into its sources.
                    with tarfile.open(disk + ".tmp", "w", format=tarfile.USTAR_FORMAT, dereference=True) as folder:
                        folder.add(f, os.path.basename(f.rstrip("/")))
                    with tarfile.open(disk + ".tmp") as folder:
                        for info in folder:
                            info.mode |= 0o755 if info.isdir() else 0o644
                            info.uid = info.gid = 0
                            info.uname = info.gname = ""
                            t.addfile(info, folder.extractfile(info) if info.isfile() else None)
                    os.remove(disk + ".tmp")
                    continue
                info = tarfile.TarInfo(os.path.basename(f).removesuffix(".aout"))
                info.mode, info.size = 0o755, os.path.getsize(f)
                with open(f, "rb") as data:
                    t.addfile(info, data)
        os.truncate(disk, (os.path.getsize(disk) + (2 << 20)) & ~((1 << 20) - 1))
        fetched = f"{tmp}/fetched.img"
        with open(fetched, "wb") as f:
            f.truncate(2 << 30)
        # The image takes the hardware's clock to be on Central European time.
        now = datetime.datetime.now(zoneinfo.ZoneInfo("Europe/Berlin")).strftime("%Y-%m-%dT%H:%M:%S")
        width, height = map(int, a.size.split("x"))
        display = "VGA,vgamem_mb=64"
        if a.size != SIZE:
            display_firmware(width, height, f"{tmp}/vgabios.bin")
            display += f",romfile={tmp}/vgabios.bin"
        screen = "gtk,grab-on-hover=on,zoom-to-fit=on" if a.show else "none"
        if a.show and a.full_screen:
            screen += ",full-screen=on"
        vm = subprocess.Popen([
            "qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", a.memory,
            "-display", screen, "-device", display, "-rtc", f"base={now}", "-nic", "user,model=virtio-net-pci" if a.net else "none",
            "-drive", f"file={a.image},if=virtio,snapshot=on",
            "-drive", f"file={disk},if=virtio,format=raw,readonly=on",
            "-drive", f"file={fetched},if=virtio,format=raw",
            "-serial", f"unix:{tmp}/serial,server=on,wait=off",
            "-serial", f"unix:{tmp}/shell,server=on,wait=off",
            "-monitor", f"unix:{tmp}/monitor,server=on,wait=off",
        ] + ([
            "-audiodev", f"wav,id=sound,path={a.audio}" if a.audio else "pa,id=sound", "-device", "ich9-intel-hda",
            "-device", "hda-output,audiodev=sound",
        ] if a.audio or a.show else []),
            # For changes to the image. It is /var/tmp otherwise, which Bazel's sandbox cannot write to.
            env={**os.environ, "TMPDIR": tmp})
        try:
            for _ in range(600):
                if os.path.exists(f"{tmp}/monitor") and os.path.exists(f"{tmp}/serial"):
                    break
                time.sleep(0.05)
            serial = Console(f"{tmp}/serial", log)
            monitor = Console(f"{tmp}/monitor", io.StringIO())
            failed = drive(a, serial, monitor, Console(f"{tmp}/shell", io.StringIO()))
            if a.show:
                vm.wait()
        finally:
            vm.terminate()
            vm.wait()
            if a.audio and os.path.exists(a.audio):
                # QEMU leaves the two lengths out.
                size = os.path.getsize(a.audio)
                with open(a.audio, "r+b") as f:
                    for at, length in (4, size - 8), (40, size - 44):
                        f.seek(at)
                        f.write(length.to_bytes(4, "little"))
        if a.fetch:
            with tarfile.open(fetched) as t:
                t.extractall(a.to, filter="data")
        return failed


def window(a, serial, monitor, shell, must):
    must(f"aux/realemu; aux/vga -m vesa -l {a.size}x32", 30)
    width, height = a.size.split("x")
    must("bind -a '#i' /dev; test -r /dev/mousein || bind -a '#m' /dev; aux/mouse ps2intellimouse", 30)
    # In pieces, since lines cannot be long.
    script = a.window + " >/dev/eia0 >[2=1]; echo >/dev/eia0; echo THE END $status >/dev/eia0; sleep 1000"
    for i in range(0, len(script), 100):
        must(f"echo -n {quote(script[i:i + 100])} >>/tmp/window", 10)
    must("echo >>/tmp/window", 10)
    must(f"{{echo '#!/bin/rc'; echo 'window 0,0,{width},{height} rc /tmp/window'}} >/tmp/start && chmod +x /tmp/start", 10)
    must("test -e /dev/eia1 || bind -a '#t' /dev; rc -i </dev/eia1 >/dev/eia1 >[2=1] &", 10)
    serial.send("rio -i /tmp/start\n")
    start = serial.at
    for step in a.do:
        what, _, rest = step.partition(" ")
        if what == "wait":
            time.sleep(float(rest))
        elif what == "until":
            serial.wait(re.escape(rest), a.timeout)
        elif what == "move":
            # QEMU moves by a distance, so this starts from the corner. 9front doubles it.
            for _ in range(12):
                monitor.send("mouse_move -120 -120\n")
                time.sleep(0.02)
            x, y = (int(n) // 2 for n in rest.split())
            while x or y:
                dx, dy = min(x, 100), min(y, 100)
                monitor.send(f"mouse_move {dx} {dy}\n")
                x, y = x - dx, y - dy
                time.sleep(0.03)
        elif what == "press":
            monitor.send(f"mouse_button {rest}\n")
        elif what == "click":
            monitor.send("mouse_button 1\n")
            time.sleep(0.1)
            monitor.send("mouse_button 0\n")
        elif what == "wheel":
            for _ in range(abs(int(rest))):
                monitor.send(f"mouse_move 0 0 {1 if int(rest) > 0 else -1}\n")
                time.sleep(0.05)
        elif what == "type":
            for c in rest:
                monitor.send(f"sendkey {KEYS.get(c, 'shift-' + c.lower() if c.isupper() else c)}\n")
                time.sleep(0.12)
        elif what == "key":
            monitor.send(f"sendkey {rest}\n")
        elif what == "run":
            # What is typed on the first serial line goes to rio.
            shell.send(rest + "\n")
        elif what == "shot":
            monitor.send(f"screendump {os.path.abspath(rest)} -f png\n")
            time.sleep(1)
        else:
            raise ValueError(step)
        time.sleep(0.1)
    time.sleep(0.5)
    print(serial.seen[start:])
    if shell.seen:
        print("== the shell\n" + shell.seen)


def drive(a, serial, monitor, shell):
    def keys(text):
        for c in text:
            monitor.send(f"sendkey {KEYS.get(c, c)}\n")
            time.sleep(0.06)

    # The loader stops at a key and then takes settings from the keyboard.
    for _ in range(12):
        keys(" ")
        time.sleep(0.15)
    keys("\nconsole=0\nboot\n")
    serial.wait(r"bootargs is .*\[.*\]", 60)
    serial.send("\n")
    serial.wait(r"user\[.*\]:", 30)
    serial.send("\n")
    serial.wait(r"(term|cpu)% ", 60)
    serial.send("prompt=(READY'% ' '')\n")
    serial.wait(r"\nREADY% ", 10)
    def run(command, seconds):
        """Returns what the command printed and its status, which is empty if all went well."""
        if len(command.encode()) > 250:
            raise ValueError(f"9front's console loses parts of lines of over 250 bytes: {command}")
        start = serial.at
        serial.send(command + "\n")
        end = serial.wait(r"\nREADY% ", seconds).start()
        output = serial.seen[start:end]
        serial.send("echo status is $\"status.\n")
        status = serial.wait(r"\nstatus is (.*)\.\n", 10)[1]
        serial.wait(r"READY% ", 10)
        return output, status

    def must(command, seconds):
        output, status = run(command, seconds)
        if status:
            raise RuntimeError(f"{output}\n{status}")

    # The disks are sdF0, sdG0 and sdH0, in the order they are given to QEMU.
    if a.files:
        must("ramfs -m /n/files && cd /n/files && tar xf /dev/sdG0/data && bind -a /n/files /bin", 120)
    if a.net:
        # What the system does by itself when it starts is at times too early for QEMU's network.
        must("ip/ipconfig loopback /dev/null 127.1; ip/ipconfig loopback /dev/null ::1; "
             "while(! grep -s 'ip=' /net/ndb) ip/ipconfig; status=''", 60)
    failed = 0
    for c in a.run:
        output, status = run(c, a.timeout)
        print(output)
        if status:
            failed = 1
            print(f"status: {status}")
    if a.fetch:
        must("cd / && tar cf /dev/sdH0/data " + " ".join(f.lstrip("/") for f in a.fetch), 300)
    if a.window:
        window(a, serial, monitor, shell, must)
    return failed


if __name__ == "__main__":
    sys.exit(main())
