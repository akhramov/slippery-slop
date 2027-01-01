/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! What a jit-test says about itself, how to run it, and whether it went well. This is derived from
//! Mozilla's js/src/tests/lib/jittests.py in Firefox ESR 153, without what only matters to other
//! systems, and to variants of a test, Valgrind and self-hosted XDR, which we do not use.

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const COOKIE: &[u8] = b"|jit-test|";
/// What the shell quits with if a test is not for it
const SKIPPED: i64 = 59;
/// And after an exception that nobody caught
const UNCAUGHT: i64 = 3;
/// How a crash is given to `Test::judge`: minus the number of Unix's signal.
pub const CRASHED: i64 = -11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Skipped,
    Failed,
}

#[derive(Debug, Default)]
pub struct Test {
    /// Its path in js/src/jit-test/tests
    pub name: String,
    pub slow: bool,
    /// Never to be run beside another one like that
    pub heavy: bool,
    pub pacific_time: bool,
    flags: Vec<String>,
    allow_oom: bool,
    allow_unhandlable_oom: bool,
    allow_overrecursed: bool,
    /// Files for before it, from the folder of libraries and from its own
    includes: Vec<String>,
    local_includes: Vec<String>,
    expect_error: String,
    expect_status: i64,
    expect_crash: bool,
    module: bool,
    /// In JavaScript
    skip_if: String,
}

/// The names of the tests among these files.
pub fn is_test(name: &str) -> bool {
    let file = name.rsplit('/').next().unwrap_or(name);
    file.ends_with(".js") && file != "shell.js" && file != "browser.js"
}

/// What the first line has after the cookie.
fn directives(text: &[u8]) -> Result<&str> {
    let line = text.split(|&c| c == b'\n').next().unwrap_or_default();
    let at = line.windows(COOKIE.len()).position(|w| w == COOKIE);
    Ok(at.map_or(Ok(""), |at| std::str::from_utf8(&line[at + COOKIE.len()..]))?)
}

/// A number as Python writes it, so `0x10` is one and `010` is not.
fn number(text: &str) -> Option<i64> {
    let (negative, digits) = match text.as_bytes().first()? {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let lower = digits.to_ascii_lowercase();
    let (base, digits) = match lower.get(..2) {
        Some("0x") => (16, &lower[2..]),
        Some("0o") => (8, &lower[2..]),
        Some("0b") => (2, &lower[2..]),
        _ => (10, &lower[..]),
    };
    // An underscore may be between two digits, or after the base.
    let separated = if base == 10 { digits } else { digits.strip_prefix('_').unwrap_or(digits) };
    if separated.split('_').any(|d| d.is_empty() || !d.chars().all(|c| c.is_digit(base))) {
        return None;
    }
    let digits = separated.replace('_', "");
    let value = i64::from_str_radix(&digits, base).ok()?;
    if base == 10 && value != 0 && digits.starts_with('0') {
        return None;
    }
    Some(if negative { -value } else { value })
}

/// A string for JavaScript.
fn js_quote(text: &str) -> String {
    let mut quoted = String::from('"');
    for c in text.chars() {
        match c {
            '"' => quoted += "\\\"",
            '\\' => quoted += "\\\\",
            '\x08' => quoted += "\\b",
            '\x0c' => quoted += "\\f",
            '\n' => quoted += "\\n",
            '\r' => quoted += "\\r",
            '\t' => quoted += "\\t",
            '\x0b' => quoted += "\\v",
            c => quoted.push(c),
        }
    }
    quoted + "\""
}

impl Test {
    /// `text` is the test, and `folder` the directives.txt beside it, which adds to what the test says.
    /// Only their first lines count.
    pub fn new(name: &str, text: &[u8], folder: &[u8]) -> Result<Test> {
        let mut test = Test { name: name.into(), ..Test::default() };
        for directives in [directives(text), directives(folder)] {
            let directives = directives.map_err(|e| format!("{name}: {e}"))?;
            for part in directives.split(';').map(str::trim).filter(|p| !p.is_empty()) {
                match part.split_once(':') {
                    Some((key, value)) if !value.is_empty() => test.set(part, key, value.trim()),
                    Some((key, _)) => test.mark(part, key)?,
                    None => test.mark(part, part)?,
                }
            }
        }
        Ok(test)
    }

    fn warn(&self, what: &str) {
        eprintln!("{}: warning: {what}", self.name);
    }

    fn set(&mut self, part: &str, key: &str, value: &str) {
        match key {
            "error" => self.expect_error = value.into(),
            "exitstatus" => match number(value) {
                Some(SKIPPED) => self.warn(&format!("{SKIPPED} means that a test was skipped")),
                Some(status) => self.expect_status = status,
                None => self.warn(&format!("couldn't parse exit status {value}")),
            },
            "thread-count" => match number(value) {
                Some(count) => self.flags.push(format!("--thread-count={count}")),
                None => self.warn(&format!("couldn't parse thread-count {value}")),
            },
            "include" => self.includes.push(value.into()),
            "local-include" => self.local_includes.push(value.into()),
            "skip-if" => {
                if !self.skip_if.is_empty() {
                    self.skip_if += " || ";
                }
                self.skip_if += &format!("({value})");
            }
            // Variants of a test are not run.
            "skip-variant-if" if value.matches(',').count() == 1 => {}
            "skip-variant-if" => self.warn("couldn't parse skip-variant-if"),
            _ => self.warn(&format!("unrecognized |jit-test| attribute {part}")),
        }
    }

    fn mark(&mut self, part: &str, key: &str) -> Result<()> {
        match key {
            "slow" => self.slow = true,
            "heavy" => self.heavy = true,
            "allow-oom" => self.allow_oom = true,
            "allow-unhandlable-oom" => self.allow_unhandlable_oom = true,
            "allow-overrecursed" => self.allow_overrecursed = true,
            "valgrind" => {}
            "tz-pacific" => self.pacific_time = true,
            "module" => self.module = true,
            // To verify that the harness works, and not for tests that fail.
            "crash" if self.name.contains("self-test") => self.expect_crash = true,
            "crash" => return Err(format!("{}: has an unexpected crash annotation", self.name).into()),
            // Variants again
            _ if key.starts_with("test-also=") || key.starts_with("test-join=") => {}
            _ if key.starts_with("--") => self.flags.push(key.into()),
            _ if key.starts_with("-P") => match key.split_whitespace().collect::<Vec<_>>()[..] {
                [_, preference] => self.flags.push(format!("--setpref={preference}")),
                _ => return Err(format!("{}: failed to parse preference {key}", self.name).into()),
            },
            _ => self.warn(&format!("unrecognized |jit-test| attribute {part}")),
        }
        Ok(())
    }

    /// The command line, which starts with `prefix`. `top` is where js/src/jit-test will be.
    pub fn command(&self, prefix: &[String], top: &str) -> Vec<String> {
        let path = format!("{top}/tests/{}", self.name);
        let folder = &path[..=path.rfind('/').unwrap_or(0)];
        let library = format!("{top}/lib/");

        let mut command = prefix.to_vec();
        // Some flags are toggles, so none may be there twice.
        for (i, flag) in self.flags.iter().enumerate() {
            if !self.flags[..i].contains(flag) {
                command.push(flag.clone());
            }
        }
        let mut add = |option: &str, value: String| command.extend([option.into(), value]);
        add("-e", format!("const platform={}", js_quote("linux")));
        add("-e", format!("const libdir={}", js_quote(&library)));
        add("-e", format!("const scriptdir={}", js_quote(folder)));
        for file in &self.includes {
            add("-f", format!("{library}{file}"));
        }
        for file in &self.local_includes {
            add("-f", format!("{folder}{file}"));
        }
        if !self.skip_if.is_empty() {
            add("-e", format!("if ({}) quit({SKIPPED})", self.skip_if));
        }
        add("--module-load-path", format!("{top}/modules/"));
        add(if self.module { "--module" } else { "-f" }, path);
        if self.allow_unhandlable_oom || self.expect_crash {
            command.push("--suppress-minidump".into());
        }
        command
    }

    /// What to make of what the test printed and its exit status. `limit` is the status that
    /// means that it took too long, unless it is the one to expect.
    pub fn judge(&self, out: &str, err: &str, status: i64, limit: i64) -> Outcome {
        let pass = |ok| if ok { Outcome::Ok } else { Outcome::Failed };
        if !self.skip_if.is_empty() && status == SKIPPED {
            return Outcome::Skipped;
        }
        if status == limit && limit != self.expect_status {
            return Outcome::Failed;
        }
        if !self.expect_error.is_empty() {
            return pass(status == UNCAUGHT && err.contains(&self.expect_error));
        }
        if out.split('\n').any(|l| l.starts_with("Trace stats check failed")) || err.contains("Assertion failed:") {
            return Outcome::Failed;
        }
        let asserted = err.contains("Assertion failure");
        if self.expect_crash {
            // The address sanitizer makes it 1, and a shell adds 128.
            let sanitized = status == 1 && (err.contains("Hit MOZ_CRASH") || err.contains("Assertion failure:"));
            return pass(sanitized || [CRASHED, 139, 138].contains(&status));
        }
        pass(
            status == self.expect_status
                || self.allow_oom && err.contains("out of memory") && !asserted && !err.contains("MOZ_CRASH")
                || self.allow_unhandlable_oom && err.contains("MOZ_CRASH([unhandlable oom]")
                || self.allow_overrecursed && err.contains("too much recursion") && !asserted,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: i64 = 6;

    fn test(line: &str, folder: &str) -> Test {
        Test::new("self-test/a.js", line.as_bytes(), folder.as_bytes()).unwrap()
    }

    #[test]
    fn numbers() {
        for (text, value) in [("3", 3), ("-3", -3), ("0x1F", 31), ("0b11", 3), ("0o17", 15), ("00", 0), ("1_0", 10)] {
            assert_eq!(number(text), Some(value), "{text}");
        }
        for text in ["", "-", "010", "0x", "1__0", "_1", "1_", "--1", "3a", "æ"] {
            assert_eq!(number(text), None, "{text}");
        }
    }

    #[test]
    fn names() {
        assert!(is_test("basic/a.js") && is_test("a.js"));
        assert!(!is_test("basic/shell.js") && !is_test("basic/browser.js") && !is_test("wasm/directives.txt"));
    }

    #[test]
    fn only_the_first_line_counts() {
        assert!(test("// |jit-test| slow\n", "").slow);
        assert!(!test("//\n// |jit-test| slow\n", "").slow);
    }

    #[test]
    fn mistakes() {
        let new = |text: &[u8]| Test::new("basic/a.js", text, b"");
        assert!(new(b"// |jit-test| crash").is_err());
        assert!(new(b"// |jit-test| -P").is_err());
        assert!(new(b"// |jit-test| \xff").is_err());
        assert!(new(b"\xff").is_ok());
        assert!(new(b"// |jit-test| nonsense; exitstatus: x; : ; skip-variant-if: a").is_ok());
    }

    #[test]
    fn commands() {
        let t = test(
            "// |jit-test| --b; -P c=1; --b; include:x.js; skip-if: p; test-also=--no; module; allow-unhandlable-oom",
            "|jit-test| local-include: y/z.js; skip-if: q:r; thread-count: 0x2; --a",
        );
        assert_eq!(
            t.command(&["js".into()], "/t"),
            [
                "js",
                "--b",
                "--setpref=c=1",
                "--thread-count=2",
                "--a",
                "-e",
                "const platform=\"linux\"",
                "-e",
                "const libdir=\"/t/lib/\"",
                "-e",
                "const scriptdir=\"/t/tests/self-test/\"",
                "-f",
                "/t/lib/x.js",
                "-f",
                "/t/tests/self-test/y/z.js",
                "-e",
                "if ((p) || (q:r)) quit(59)",
                "--module-load-path",
                "/t/modules/",
                "--module",
                "/t/tests/self-test/a.js",
                "--suppress-minidump",
            ]
        );
    }

    #[test]
    fn outcomes() {
        use Outcome::*;
        for (line, out, err, status, outcome) in [
            ("", "", "", 0, Ok),
            ("", "", "", 3, Failed),
            ("", "", "", SKIPPED, Failed),
            ("skip-if: a", "", "", SKIPPED, Skipped),
            ("", "a\nTrace stats check failed", "", 0, Failed),
            ("", "", "Assertion failed: a", 0, Failed),
            ("error: TypeError", "", "a.js:1: TypeError: b", 3, Ok),
            ("error: TypeError", "", "a.js:1: TypeError: b", 0, Failed),
            ("error: TypeError", "", "a.js:1: RangeError", 3, Failed),
            ("exitstatus: 6", "", "", LIMIT, Ok),
            ("allow-overrecursed", "", "too much recursion", LIMIT, Failed),
            ("allow-overrecursed", "", "too much recursion", 3, Ok),
            ("allow-oom", "", "out of memory", 3, Ok),
            ("allow-oom", "", "out of memory\nHit MOZ_CRASH(a)", CRASHED, Failed),
            ("allow-unhandlable-oom", "", "Hit MOZ_CRASH([unhandlable oom] a)", CRASHED, Ok),
            ("crash", "", "", CRASHED, Ok),
            ("crash", "", "Hit MOZ_CRASH(a)", 1, Ok),
            ("crash", "", "", 0, Failed),
        ] {
            let t = test(&format!("// |jit-test| {line}"), "");
            assert_eq!(t.judge(out, err, status, LIMIT), outcome, "{line}: {err}, {status}");
        }
    }
}
