//! What the command line says.

use std::iter;

pub const SIZE: &str = "1024x768";

pub const USAGE: &str = "\
usage: vm [-h] [--files [FILE ...]] [--run [COMMAND ...]] [--fetch [PATH ...]] [--to DIR]
          [--window COMMAND] [--do [STEP ...]] [--net] [--audio FILE.wav] [--show | --no-show]
          [--size WIDTHxHEIGHT] [--full-screen | --no-full-screen] [--timeout SECONDS]
          [--memory SIZE] [--log FILE] image
";

pub const HELP: &str = r#"Runs programs in a 9front VM and prints what they say.

    aspect run //burrow:vm -- [--files FILE...] [--run COMMAND...] [--fetch PATH... --to DIR] [--timeout SECONDS]
                               [--window COMMAND --do STEP...] [--audio FILE.wav] [--show]

The image is not changed. The files, or folders in /n/files, are on the path of the commands, which rc runs one by one.
Afterwards the paths to fetch are copied out of the VM. At last a command runs in a window that
fills the screen in rio, while these steps are taken: "wait SECONDS", "until TEXT" (in what the
command prints, for at most --timeout), "move X Y", "press BUTTONS", "click", "wheel STEPS", "type TEXT",
"key QEMU-NAME", "run COMMAND" (in a shell beside rio) and "shot FILE.png".

  image                 comes from Bazel
  --files [FILE ...]    files and folders to put in the VM
  --run [COMMAND ...]   commands to run
  --fetch [PATH ...]    what to copy out of the VM
  --to DIR              where to copy it, here if not given
  --window COMMAND      what to run in a window
  --do [STEP ...]       what to do there
  --net                 a network, in which this computer is 10.0.2.2
  --audio FILE.wav      a sound card that plays into this file
  --show, --no-show     show the screen, play the sound, and leave the VM to you after the steps
  --size WIDTHxHEIGHT   of the screen, 1024x768 if not given
  --full-screen, --no-full-screen
                        with --show
  --timeout SECONDS     for each command, 60 if not given
  --memory SIZE         of the VM, 4G if not given
  --log FILE            where to write the whole console
  -h, --help            show this
"#;

/// With a dash before them, and in the order of the help.
const OPTIONS: [&str; 17] = [
    "--help", "--files", "--run", "--fetch", "--to", "--window", "--do", "--net", "--audio", "--show",
    "--no-show", "--size", "--full-screen", "--no-full-screen", "--timeout", "--memory", "--log",
];

#[derive(Debug, PartialEq)]
pub struct Arguments {
    pub image: String,
    pub files: Vec<String>,
    pub run: Vec<String>,
    pub fetch: Vec<String>,
    pub to: String,
    pub window: Option<String>,
    pub steps: Vec<String>,
    pub net: bool,
    pub audio: Option<String>,
    pub show: bool,
    pub size: String,
    pub full_screen: bool,
    pub timeout: f64,
    pub memory: String,
    pub log: String,
}

/// Why there is nothing to run.
#[derive(Debug, PartialEq)]
pub enum Stop {
    Help,
    Wrong(String),
}

/// An option, and what follows its `=`.
type Found<'a> = (&'static str, Option<&'a str>);

/// Tells options from values. An option can be cut short as long as it is clear which is meant. What only
/// looks like one is a value if it has a space, as commands have, or is a number.
fn option(word: &str) -> Result<Option<Found<'_>>, Stop> {
    if !word.starts_with('-') || word == "-" {
        return Ok(None);
    }
    if word == "-h" {
        return Ok(Some(("--help", None)));
    }
    let (name, value) = word.split_once('=').map_or((word, None), |(name, value)| (name, Some(value)));
    if let Some(exact) = OPTIONS.iter().find(|option| **option == name) {
        return Ok(Some((exact, value)));
    }
    let close: Vec<_> = OPTIONS.iter().filter(|o| name.starts_with("--") && o.starts_with(name)).collect();
    match close[..] {
        [one] => return Ok(Some((one, value))),
        [] => {}
        _ => {
            let all = close.iter().map(|o| **o).collect::<Vec<_>>().join(", ");
            return Err(Stop::Wrong(format!("ambiguous option: {word} could match {all}")));
        }
    }
    let number = word[1..].starts_with(|c: char| c.is_ascii_digit() || c == '.') && word.parse::<f64>().is_ok();
    if number || word.contains(' ') {
        return Ok(None);
    }
    Err(Stop::Wrong(format!("unrecognized arguments: {word}")))
}

impl Arguments {
    pub fn parse(words: Vec<String>) -> Result<Self, Stop> {
        let mut a = Self {
            image: String::new(),
            files: Vec::new(),
            run: Vec::new(),
            fetch: Vec::new(),
            to: ".".into(),
            window: None,
            steps: Vec::new(),
            net: false,
            audio: None,
            show: false,
            size: SIZE.into(),
            full_screen: false,
            timeout: 60.0,
            memory: "4G".into(),
            log: "/dev/null".into(),
        };
        let (mut image, mut extra) = (None, Vec::new());
        let mut words = words.into_iter().peekable();
        while let Some(word) = words.next() {
            if word == "--" {
                // No options after this.
                for word in words.by_ref() {
                    if image.is_none() {
                        image = Some(word);
                    } else {
                        extra.push(word);
                    }
                }
                break;
            }
            let Some((name, value)) = option(&word)? else {
                if image.is_none() {
                    image = Some(word);
                } else {
                    extra.push(word);
                }
                continue;
            };
            let value = value.map(String::from);
            let is_value = |word: &String| word != "--" && matches!(option(word), Ok(None));
            match name {
                "--files" | "--run" | "--fetch" | "--do" => {
                    let values = match value {
                        Some(value) => vec![value],
                        None => iter::from_fn(|| words.next_if(is_value)).collect(),
                    };
                    *match name {
                        "--files" => &mut a.files,
                        "--run" => &mut a.run,
                        "--fetch" => &mut a.fetch,
                        _ => &mut a.steps,
                    } = values;
                }
                "--to" | "--window" | "--audio" | "--size" | "--timeout" | "--memory" | "--log" => {
                    let Some(value) = value.or_else(|| words.next_if(is_value)) else {
                        return Err(Stop::Wrong(format!("argument {name}: expected one argument")));
                    };
                    match name {
                        "--to" => a.to = value,
                        "--window" => a.window = Some(value),
                        "--audio" => a.audio = Some(value),
                        "--size" => a.size = value,
                        "--memory" => a.memory = value,
                        "--log" => a.log = value,
                        _ => {
                            a.timeout = value.trim().parse().map_err(|_| {
                                Stop::Wrong(format!("argument --timeout: invalid float value: '{value}'"))
                            })?
                        }
                    }
                }
                _ => {
                    if let Some(value) = value {
                        return Err(Stop::Wrong(format!("argument {name}: ignored explicit argument '{value}'")));
                    }
                    match name {
                        "--net" => a.net = true,
                        "--show" => a.show = true,
                        "--no-show" => a.show = false,
                        "--full-screen" => a.full_screen = true,
                        "--no-full-screen" => a.full_screen = false,
                        _ => return Err(Stop::Help),
                    }
                }
            }
        }
        a.image = image.ok_or_else(|| Stop::Wrong("the following arguments are required: image".into()))?;
        if !extra.is_empty() {
            return Err(Stop::Wrong(format!("unrecognized arguments: {}", extra.join(" "))));
        }
        Ok(a)
    }

    /// The width and the height of the screen.
    pub fn screen(&self) -> crate::Result<(u16, u16)> {
        let (width, height) = self.size.split_once('x').ok_or("--size is not like 1024x768")?;
        Ok((width.parse()?, height.parse()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(words: &[&str]) -> Result<Arguments, Stop> {
        Arguments::parse(words.iter().map(|word| word.to_string()).collect())
    }

    fn wrong(words: &[&str]) -> String {
        match parse(words) {
            Err(Stop::Wrong(why)) => why,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn defaults() {
        let a = parse(&["9front"]).unwrap();
        assert_eq!((a.image.as_str(), a.to.as_str(), a.size.as_str()), ("9front", ".", "1024x768"));
        assert_eq!((a.timeout, a.memory.as_str(), a.log.as_str()), (60.0, "4G", "/dev/null"));
        assert!(!a.net && !a.show && !a.full_screen && a.window.is_none() && a.audio.is_none());
        assert_eq!(a.screen().unwrap(), (1024, 768));
    }

    #[test]
    fn many_values() {
        let a = parse(&["9front", "--files", "a", "b", "--net", "--run", "-x y", "ls -l", "-1", "-", "--do", "--to", "d"]);
        let a = a.unwrap();
        assert_eq!(a.files, ["a", "b"]);
        assert_eq!(a.run, ["-x y", "ls -l", "-1", "-"]);
        assert!(a.net && a.steps.is_empty() && a.to == "d");
        // The last one counts.
        assert_eq!(parse(&["i", "--run", "a", "b", "--run", "c"]).unwrap().run, ["c"]);
    }

    #[test]
    fn image_anywhere() {
        assert_eq!(parse(&["--net", "i", "--run", "a"]).unwrap().image, "i");
        assert_eq!(parse(&["--run", "a", "--timeout", "5", "i"]).unwrap().timeout, 5.0);
        assert_eq!(parse(&["--run", "a", "--", "i"]).unwrap().image, "i");
        assert_eq!(parse(&["--run=a b", "i"]).unwrap().run, ["a b"]);
    }

    #[test]
    fn switches() {
        let a = parse(&["i", "--show", "--full-screen", "--no-full-screen"]).unwrap();
        assert!(a.show && !a.full_screen);
        assert!(!parse(&["i", "--show", "--no-show"]).unwrap().show);
        assert_eq!(parse(&["i", "--time", "7"]).unwrap().timeout, 7.0);
    }

    #[test]
    fn mistakes() {
        assert_eq!(parse(&["-h"]), Err(Stop::Help));
        assert_eq!(wrong(&["--files", "i"]), "the following arguments are required: image");
        assert_eq!(wrong(&["i", "--nothing"]), "unrecognized arguments: --nothing");
        assert_eq!(wrong(&["i", "j", "k"]), "unrecognized arguments: j k");
        assert_eq!(wrong(&["i", "--to"]), "argument --to: expected one argument");
        assert_eq!(wrong(&["i", "--net=1"]), "argument --net: ignored explicit argument '1'");
        assert_eq!(wrong(&["i", "--timeout", "x"]), "argument --timeout: invalid float value: 'x'");
        assert_eq!(wrong(&["i", "--s"]), "ambiguous option: --s could match --show, --size");
    }
}
