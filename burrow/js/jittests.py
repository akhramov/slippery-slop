#!/usr/bin/env python3
"""Runs SpiderMonkey's jit-tests in 9front.

    jittests.py --source FIREFOX --js JS.aout --image IMAGE --out DIR [--shards N] [FOLDER or TEST...]

Mozilla's harness says how to run each test and what to expect; it cannot run in 9front itself.
"""

import argparse, collections, os, re, subprocess, sys, tarfile

HERE = os.path.dirname(os.path.abspath(__file__))
THERE = "/n/files/jit-test"


def quote(word):
    return "'" + word.replace("'", "''") + "'"


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--source", required=True)
    p.add_argument("--js", required=True)
    p.add_argument("--image", required=True)
    p.add_argument("--out", required=True)
    p.add_argument("--shards", type=int, default=3)
    p.add_argument("--memory", default="2560M")
    p.add_argument("--seconds", type=int, default=30, help="for each test")
    p.add_argument("--timeout", type=int, default=3000, help="for each shard")
    p.add_argument("folders", nargs="*", help="or single tests, like basic/bug1.js")
    a = p.parse_args()
    os.makedirs(a.out, exist_ok=True)

    top = os.path.join(a.source, "js/src")
    sys.path.insert(0, os.path.join(top, "tests"))
    for path in ("python/mozbuild", "testing/mozbase/mozinfo", "testing/mozbase/mozfile", "testing/mozbase/mozprocess"):
        sys.path.insert(0, os.path.join(a.source, path))
    from lib import jittests

    options = argparse.Namespace(unusable_error_status=False, ignore_timeouts=[])
    folders = a.folders or sorted(os.listdir(jittests.TEST_DIR))
    tests, slow = [], 0
    for folder in folders:
        for path in sorted(jittests.find_tests(folder)):
            name = os.path.relpath(path, jittests.TEST_DIR)
            if name != folder and not name.startswith(folder + os.sep):
                continue
            t = jittests.JitTest.from_file(path, argparse.Namespace(
                valgrind=False, valgrind_all=False, test_reflect_stringify=None))
            if t.enable and not t.slow and not t.heavy:
                tests.append(t)
            else:
                slow += 1

    data = os.path.join(a.out, "jit-test.tar")
    with tarfile.open(data, "w") as t:
        for part in ("lib", "modules", "tests"):
            t.add(os.path.join(top, "jit-test", part), "jit-test/" + part)
        for name in ("shell.js", "Math/shell.js", "reflect-parse/Match.js"):  # some load these from there
            t.add(os.path.join(top, "tests/non262", name), "tests/non262/" + name)

    running = []
    for shard in range(a.shards):
        script = os.path.join(a.out, f"shard{shard}.rc")
        with open(script, "w") as f:
            for i, t in enumerate(tests):
                if i % a.shards != shard:
                    continue
                with open(t.path, encoding="utf-8", errors="replace") as source:
                    text = source.read()
                # A limit of ours would take the place of the interrupts that these are about.
                own = re.search("interrupt|timeout", text, re.I)
                limit = [] if own else ["-e", f"timeout({a.seconds})"]
                command = t.command(
                    ["js"] + limit + ["-f", THERE + "/lib/prologue.js"],
                    THERE + "/lib/", THERE + "/modules/", "/tmp", THERE + "/tests/",
                )
                command = [w.replace("tests//", "tests/") for w in command]
                f.write(f"echo; echo '@@@' {i}\n")
                f.write("TZ=PST8PDT " if t.tz_pacific else "")
                f.write(" ".join(map(quote, command)) + " </dev/null >/tmp/o >[2]/tmp/e\n")
                f.write("echo '@@=' $\"status\ndd -if /tmp/e -bs 2000 -count 10 -quiet 1 | sed 's/^/@@e /'\ngrep 'Trace stats check failed' /tmp/o\n")
            f.write("echo; echo '@@@' end\nstatus=()\n")
        running.append(subprocess.Popen(
            [sys.executable, "-B", os.path.join(HERE, "../vm.py"), a.image, "--files", a.js, data, script,
             "--run", "cd /n/files && tar xf jit-test.tar && rm jit-test.tar", f"rc /n/files/shard{shard}.rc",
             "--timeout", str(a.timeout), "--memory", a.memory, "--log", os.path.join(a.out, f"shard{shard}.log")],
            stdout=subprocess.DEVNULL, stderr=open(os.path.join(a.out, f"shard{shard}.err"), "w")))
    for r in running:
        r.wait()

    count, failed, seen = collections.Counter(), [], set()
    for shard in range(a.shards):
        with open(os.path.join(a.out, f"shard{shard}.log"), errors="replace") as f:
            parts = re.split(r"\n@@@ (\d+|end)\n", f.read())
        for i, text in zip(parts[1::2], parts[2::2]):
            m = re.search(r"^@@= ?(.*)$", text, re.M)
            if i == "end" or not m:
                continue
            seen.add(int(i))
            t, status = tests[int(i)], m[1]
            err = "\n".join(l[4:] for l in text.split("\n") if l.startswith("@@e "))
            number = re.search(r": (\d+)$", status)
            crashed = "sys: trap" in status or "sys: trap" in err
            rc = 0 if not status else -11 if crashed else int(number[1]) if number else 255
            result = jittests.check_output(text if "Trace stats" in text else "", err, rc, rc == 6 != t.expect_status, t, options)
            result = {True: "OK", False: "FAILED"}.get(result, getattr(result, "name", str(result)))
            count[result] += 1
            if result == "FAILED":
                failed.append((t.relpath_tests, status, err.strip().split("\n")))
    missing = [t.relpath_tests for i, t in enumerate(tests) if i not in seen]
    with open(os.path.join(a.out, "failed.txt"), "w") as f:
        for name, status, err in sorted(failed):
            f.write(f"{name}\t{status}\t{' / '.join(err)[:400]}\n")
        for name in missing:
            f.write(f"{name}\tdid not run\n")
    print(f"{len(tests)} tests: {dict(count)}, {len(missing)} did not run; {slow} slow, heavy or disabled ones left out")
    return bool(failed or missing)


if __name__ == "__main__":
    sys.exit(main())
