//! Runs SpiderMonkey's jit-tests in 9front.
//!
//! Mozilla's harness says how to run each test and what to expect, but it cannot run in 9front itself. So
//! this writes a script with all of the commands for each VM, and reads what the consoles said afterwards.

mod harness;

use harness::{Outcome, Result, Test, CRASHED};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};

const USAGE: &str = "usage: aspect run //burrow/js:jittests -- --out DIR [OPTION...] [FOLDER or TEST...]

Tests are named like basic/bug1.js, and all of them are run if none is given. DIR gets failed.txt and the
consoles of the VMs.

  --shards N         that many VMs at once (3)
  --memory SIZE      for each VM (2560M)
  --seconds N        for each test (30)
  --timeout SECONDS  for each VM (3000)

These come from Bazel otherwise:

  --source PATH      Firefox's source, as an archive or a folder
  --js PATH          the shell for 9front, or the folder that it is in
  --image PATH       9front
  --vm PROGRAM       what //burrow:vm is";

/// Where the scripts find the tests.
const THERE: &str = "/n/files/jit-test";
/// In js/src. Some tests load the last ones from there.
const PARTS: [&str; 6] = [
    "jit-test/lib",
    "jit-test/modules",
    "jit-test/tests",
    "tests/non262/shell.js",
    "tests/non262/Math/shell.js",
    "tests/non262/reflect-parse/Match.js",
];
/// The shell's exit status after `timeout`.
const TOO_LONG: i64 = 6;

struct Options {
    out: PathBuf,
    shards: usize,
    memory: String,
    seconds: u32,
    timeout: u32,
    source: PathBuf,
    js: PathBuf,
    image: PathBuf,
    vm: PathBuf,
    folders: Vec<String>,
}

/// Nothing if the user wants help.
fn options(words: impl Iterator<Item = String>) -> Result<Option<Options>> {
    // Bazel runs this in a folder of its own, where its files are, but the user is elsewhere.
    let here = std::env::current_dir()?;
    let user = std::env::var_os("BUILD_WORKING_DIRECTORY").map_or(here.clone(), PathBuf::from);
    let given = |name| std::env::var_os(name).map(|path| here.join(path));
    let (mut source, mut js) = (given("JITTESTS_SOURCE"), given("JITTESTS_JS"));
    let (mut image, mut vm) = (given("JITTESTS_IMAGE"), given("JITTESTS_VM"));
    let (mut out, mut memory, mut folders) = (None, String::from("2560M"), Vec::new());
    let (mut shards, mut seconds, mut timeout) = (3, 30, 3000);

    let mut words = words.peekable();
    while let Some(word) = words.next() {
        if word == "--help" || word == "-h" {
            return Ok(None);
        }
        if !word.starts_with('-') {
            folders.push(word.trim_end_matches('/').to_string());
            continue;
        }
        let (name, value) = match word.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (&word[..], words.next_if(|w| !w.starts_with("--"))),
        };
        let value = value.ok_or_else(|| format!("{name} needs a value, or is not an option; see --help"))?;
        let count = || value.parse::<u32>().ok().filter(|&n| n > 0).ok_or(format!("{name}: {value} is not a count"));
        let path = || Some(user.join(&value));
        match name {
            "--out" => out = path(),
            "--shards" => shards = count()? as usize,
            "--memory" => memory = value,
            "--seconds" => seconds = count()?,
            "--timeout" => timeout = count()?,
            "--source" => source = path(),
            "--js" => js = path(),
            "--image" => image = path(),
            "--vm" => vm = path(),
            _ => return Err(format!("{name} is not an option; see --help").into()),
        }
    }
    Ok(Some(Options {
        out: out.ok_or("--out is missing; see --help")?,
        source: source.ok_or("--source is missing")?,
        js: js.ok_or("--js is missing")?,
        image: image.ok_or("--image is missing")?,
        vm: vm.ok_or("--vm is missing")?,
        shards,
        memory,
        seconds,
        timeout,
        folders,
    }))
}

/// A folder that is gone at the end.
struct Temporary(PathBuf);

impl Temporary {
    fn new() -> Result<Temporary> {
        let path = std::env::temp_dir().join(format!("jittests-{}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Temporary(path))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn must(command: &mut Command) -> Result<()> {
    let status = command.status().map_err(|e| format!("{}: {e}", command.get_program().display()))?;
    if !status.success() {
        return Err(format!("{}: {status}", command.get_program().display()).into());
    }
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    Ok(fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?)
}

/// Adds the names of all tests in a folder, which has the name `prefix` with a slash.
fn find(folder: &Path, prefix: &str, names: &mut Vec<String>) -> Result<()> {
    for entry in fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let entry = entry?;
        let name = format!("{prefix}{}", entry.file_name().to_str().ok_or("a test's name is not UTF-8")?);
        if entry.file_type()?.is_dir() {
            find(&entry.path(), &(name + "/"), names)?;
        } else if harness::is_test(&name) {
            names.push(name);
        }
    }
    Ok(())
}

/// Those in the folders, in their order. Without any, those of each folder there is.
fn choose(mut names: Vec<String>, folders: &[String]) -> Result<Vec<String>> {
    names.sort();
    let all = names.iter().filter_map(|n| n.split('/').next()).collect::<BTreeSet<_>>();
    let given = folders.iter().map(|f| &f[..]);
    let folders = if folders.is_empty() { Vec::from_iter(all) } else { given.collect() };
    let mut chosen = Vec::new();
    for folder in folders {
        let before = chosen.len();
        let inside = |n: &&String| n.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        chosen.extend(names.iter().filter(inside).cloned());
        if chosen.len() == before {
            return Err(format!("there are no tests in {folder}").into());
        }
    }
    Ok(chosen)
}

/// For rc.
fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "''"))
}

/// Whether a test is about interrupts. A limit of ours would take their place.
fn has_own_limit(text: &[u8]) -> bool {
    let text = text.to_ascii_lowercase();
    let has = |word: &[u8]| text.windows(word.len()).any(|w| w == word);
    has(b"interrupt") || has(b"timeout")
}

/// What runs a test and prints its number, its status, and the start of its errors.
fn script(number: usize, test: &Test, js: &str, limit: Option<u32>) -> String {
    let mut prefix = vec![js.to_string()];
    if let Some(seconds) = limit {
        prefix.extend(["-e".into(), format!("timeout({seconds})")]);
    }
    prefix.extend(["-f".into(), format!("{THERE}/lib/prologue.js")]);
    let zone = if test.pacific_time { "TZ=PST8PDT " } else { "" };
    let words = test.command(&prefix, THERE);
    let command = words.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" ");
    format!(
        "echo; echo '@@@' {number}
{zone}{command} </dev/null >/tmp/o >[2]/tmp/e
echo '@@=' $\"status
dd -if /tmp/e -bs 2000 -count 10 -quiet 1 | sed 's/^/@@e /'
grep 'Trace stats check failed' /tmp/o
"
    )
}

/// What the console said about one test
struct Report<'a> {
    number: usize,
    /// As 9front has it: empty, or a text that ends with the number
    status: &'a str,
    err: String,
    /// All of it
    text: &'a str,
}

fn reports(console: &str) -> Vec<Report<'_>> {
    const MARK: &str = "\n@@@ ";
    // Where each mark starts, and the text after it.
    let mut marks = Vec::new();
    let mut at = 0;
    while let Some(found) = console[at..].find(MARK) {
        let (start, name) = (at + found, at + found + MARK.len());
        at = start + 1;
        let Some(length) = console[name..].find('\n') else { break };
        let number = &console[name..name + length];
        if number == "end" || number.parse::<usize>().is_ok() {
            at = name + length + 1;
            marks.push((start, number, at));
        }
    }
    let ends = marks.iter().skip(1).map(|m| m.0).chain([console.len()]);
    let report = |(&(_, number, start), end): (&(usize, &str, usize), usize)| {
        let text = &console[start..end];
        let status = text.split('\n').find_map(|l| l.strip_prefix("@@="))?;
        let err = text.split('\n').filter_map(|l| l.strip_prefix("@@e ")).collect::<Vec<_>>().join("\n");
        Some(Report { number: number.parse().ok()?, status: status.strip_prefix(' ').unwrap_or(status), err, text })
    };
    marks.iter().zip(ends).filter_map(report).collect()
}

/// The status in Unix's way.
fn exit_status(report: &Report) -> i64 {
    if report.status.is_empty() {
        return 0;
    }
    if report.status.contains("sys: trap") || report.err.contains("sys: trap") {
        return CRASHED;
    }
    let number = report.status.rsplit_once(": ").map(|(_, n)| n);
    number.filter(|n| n.bytes().all(|c| c.is_ascii_digit())).and_then(|n| n.parse().ok()).unwrap_or(255)
}

fn judge(test: &Test, report: &Report) -> Outcome {
    // The console only has the line that matters of what the test printed.
    test.judge(report.text, &report.err, exit_status(report), TOO_LONG)
}

/// Returns whether all went well.
fn run(o: &Options) -> Result<bool> {
    fs::create_dir_all(&o.out).map_err(|e| format!("{}: {e}", o.out.display()))?;
    let out = o.out.canonicalize()?;
    let js = if o.js.is_dir() { o.js.join("js") } else { o.js.clone() };
    // The VM has the program under this name.
    let command = js.file_name().and_then(|n| n.to_str()).ok_or("--js has no name")?;
    let command = command.strip_suffix(".aout").unwrap_or(command);

    let temporary = Temporary::new()?;
    let source = if o.source.is_dir() {
        o.source.clone()
    } else {
        eprintln!("Unpacking Firefox's tests");
        must(
            Command::new("tar")
                .arg("-xf")
                .arg(&o.source)
                .arg("-C")
                .arg(&temporary.0)
                .args(["--strip-components=1", "--wildcards"])
                .args(PARTS.map(|p| format!("*/js/src/{p}"))),
        )?;
        temporary.0.clone()
    };
    let top = source.join("js/src");
    let folder = top.join("jit-test/tests");

    let mut names = Vec::new();
    find(&folder, "", &mut names)?;
    let (mut tests, mut left_out) = (Vec::new(), 0);
    for name in choose(names, &o.folders)? {
        let path = folder.join(&name);
        let text = read(&path)?;
        let beside = path.with_file_name("directives.txt");
        let beside = if beside.exists() { read(&beside)? } else { Vec::new() };
        let test = Test::new(&name, &text, &beside)?;
        if test.slow || test.heavy {
            left_out += 1;
        } else {
            tests.push((test, has_own_limit(&text)));
        }
    }

    let data = out.join("jit-test.tar");
    must(
        Command::new("tar")
            .arg("-cf")
            .arg(&data)
            .arg("-C")
            .arg(&top)
            .args(["--format=ustar", "--owner=0", "--group=0", "--numeric-owner", "--mode=u+w,a+rX"])
            .args(PARTS),
    )?;
    drop(temporary);

    let shards = o.shards.min(tests.len());
    eprintln!("Running {} tests in {shards} VMs", tests.len());
    let mut running: Vec<(usize, Child)> = Vec::new();
    for shard in 0..shards {
        let file = |kind: &str| out.join(format!("shard{shard}.{kind}"));
        let mut text = String::new();
        for (i, (test, own_limit)) in tests.iter().enumerate().skip(shard).step_by(shards) {
            text += &script(i, test, command, (!own_limit).then_some(o.seconds));
        }
        fs::write(file("rc"), text + "echo; echo '@@@' end\nstatus=()\n")?;
        // Not to be taken for this one's if the VM does not start.
        if let Err(e) = fs::remove_file(file("log")) {
            if e.kind() != ErrorKind::NotFound {
                return Err(e.into());
            }
        }
        let vm = Command::new(&o.vm)
            .arg(&o.image)
            .arg("--files")
            .args([&js, &data, &file("rc")])
            .args(["--run", "cd /n/files && tar xf jit-test.tar && rm jit-test.tar"])
            .arg(format!("rc /n/files/shard{shard}.rc"))
            .args(["--timeout", &o.timeout.to_string(), "--memory", &o.memory, "--log"])
            .arg(file("log"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(file("err"))?)
            .spawn();
        running.push((shard, vm.map_err(|e| format!("{}: {e}", o.vm.display()))?));
    }
    for (shard, mut vm) in running {
        let status = vm.wait()?;
        if !status.success() {
            eprintln!("VM {shard}: {status}; see {}", out.join(format!("shard{shard}.err")).display());
        }
    }

    let (mut ok, mut skipped, mut failed) = (0, 0, Vec::new());
    let mut seen = vec![false; tests.len()];
    for shard in 0..shards {
        let console = fs::read(out.join(format!("shard{shard}.log"))).unwrap_or_default();
        for report in reports(&String::from_utf8_lossy(&console)) {
            let Some((test, _)) = tests.get(report.number) else { continue };
            seen[report.number] = true;
            match judge(test, &report) {
                Outcome::Ok => ok += 1,
                Outcome::Skipped => skipped += 1,
                Outcome::Failed => {
                    let err = report.err.trim().replace('\n', " / ").chars().take(400).collect::<String>();
                    failed.push(format!("{}\t{}\t{err}\n", test.name, report.status));
                }
            }
        }
    }
    failed.sort();
    let missing = tests.iter().zip(&seen).filter(|(_, &seen)| !seen).map(|((test, _), _)| &test.name);
    let missing = missing.map(|name| format!("{name}\tdid not run\n")).collect::<Vec<_>>();
    let mut list = File::create(out.join("failed.txt"))?;
    list.write_all((failed.concat() + &missing.concat()).as_bytes())?;
    println!(
        "{} tests: {ok} OK, {skipped} skipped, {} failed, {} did not run; {left_out} slow or heavy ones left out",
        tests.len(),
        failed.len(),
        missing.len()
    );
    Ok(failed.is_empty() && missing.is_empty())
}

fn main() -> ExitCode {
    let result = options(std::env::args().skip(1)).and_then(|o| match o {
        Some(o) => run(&o),
        None => {
            println!("{USAGE}");
            Ok(true)
        }
    });
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("jittests: {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choosing() {
        let names = || ["b/c/d.js", "b/a.js", "b-c/a.js", "a/b.js"].map(String::from).to_vec();
        let chosen = |folders: &[&str]| choose(names(), &Vec::from_iter(folders.iter().map(|f| f.to_string())));
        assert_eq!(chosen(&[]).unwrap(), ["a/b.js", "b/a.js", "b/c/d.js", "b-c/a.js"]);
        assert_eq!(chosen(&["b/c", "a/b.js"]).unwrap(), ["b/c/d.js", "a/b.js"]);
        assert!(chosen(&["b/a"]).is_err());
    }

    #[test]
    fn scripts() {
        let test = Test::new("a/b.js", b"// |jit-test| tz-pacific; skip-if: 'a'", b"").unwrap();
        let text = script(7, &test, "js", Some(30));
        assert!(text.starts_with(
            "echo; echo '@@@' 7\nTZ=PST8PDT 'js' '-e' 'timeout(30)' '-f' '/n/files/jit-test/lib/prologue.js' '-e' "
        ));
        assert!(text.contains(" 'if ((''a'')) quit(59)' "));
        assert!(!script(7, &test, "js", None).contains("timeout"));
        assert!(has_own_limit(b"setInterruptCallback") && has_own_limit(b"TimeOut(1)") && !has_own_limit(b"time out"));
    }

    #[test]
    fn consoles() {
        let console = "% rc x\n\n@@@ 3\n@@= \n\n@@@ 14\n@@= js 52: 3\n@@e a: b\n@@e c\n@@@ x\n\n@@@ 5\n\n@@@ 6\n\
                       @@= js 9: sys: trap: fault\n\n@@@ end\n@@= \n";
        let reports = reports(console);
        let seen = reports.iter().map(|r| (r.number, r.status, &r.err[..], exit_status(r))).collect::<Vec<_>>();
        assert_eq!(seen, [(3, "", "", 0), (14, "js 52: 3", "a: b\nc", 3), (6, "js 9: sys: trap: fault", "", CRASHED)]);
    }

    #[test]
    fn statuses() {
        let status = |status| exit_status(&Report { number: 0, status, err: String::new(), text: "" });
        assert_eq!([status("js 1: 6"), status("js 1: killed"), status("x")], [6, 255, 255]);
    }
}
