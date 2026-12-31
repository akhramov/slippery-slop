/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Choosing a file. Rio has no dialog for that, so Firefox asks for the path, and this looks at the answer.

use std::ffi::CStr;
use std::path::{Component, Path, PathBuf};

/// As in nsIFilePicker
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Open,
    Save,
    Folder,
    OpenMany,
}

/// What the question begins with. Of what is to be opened that is only the folder, so that a page cannot get
/// a file by making somebody press Enter.
pub fn suggestion(mode: Mode, folder: &str, name: &str) -> String {
    let folder = folder.trim_end_matches('/');
    match mode {
        Mode::Folder if folder.is_empty() => "/".into(),
        Mode::Folder => folder.into(),
        Mode::Save => format!("{folder}/{name}"),
        Mode::Open | Mode::OpenMany => format!("{folder}/"),
    }
}

/// The path without `.` and `..`
fn clean(path: &Path) -> PathBuf {
    let mut to = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::Normal(name) => to.push(name),
            Component::ParentDir => {
                to.pop();
            }
            _ => {}
        }
    }
    to
}

/// The file and whether it exists, or what is wrong with the answer.
pub fn choose(mode: Mode, folder: &str, answer: &str) -> Result<(PathBuf, bool), &'static CStr> {
    let answer = answer.trim();
    if answer.is_empty() {
        return Err(c"This is not a path.");
    }
    let path = clean(&Path::new(folder).join(answer));
    let exists = path.exists();
    match mode {
        Mode::Save if path.is_dir() => Err(c"This is a folder."),
        Mode::Save if !path.parent().is_some_and(Path::is_dir) => Err(c"There is no such folder."),
        Mode::Save => Ok((path, exists)),
        Mode::Folder if !exists => Err(c"There is no such folder."),
        Mode::Folder if !path.is_dir() => Err(c"This is not a folder."),
        Mode::Open | Mode::OpenMany if !exists => Err(c"There is no such file."),
        Mode::Open | Mode::OpenMany if path.is_dir() => Err(c"This is a folder."),
        _ => Ok((path, true)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions() {
        assert_eq!(suggestion(Mode::Save, "/usr/glenda", "a.html"), "/usr/glenda/a.html");
        assert_eq!(suggestion(Mode::Open, "/usr/glenda/", "a.html"), "/usr/glenda/");
        assert_eq!(suggestion(Mode::Folder, "/", ""), "/");
    }

    #[test]
    fn answers() {
        let folder = std::env::temp_dir().join(format!("rio-choose-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("inner")).unwrap();
        std::fs::write(folder.join("file"), "x").unwrap();
        let at = folder.to_str().unwrap();
        let file = clean(&folder.join("file"));
        assert_eq!(choose(Mode::Open, at, " file "), Ok((file.clone(), true)));
        assert_eq!(choose(Mode::Open, "/", &format!("{at}/inner/../file")), Ok((file.clone(), true)));
        assert_eq!(choose(Mode::Open, at, "none"), Err(c"There is no such file."));
        assert_eq!(choose(Mode::Open, at, "inner"), Err(c"This is a folder."));
        assert_eq!(choose(Mode::Open, at, " "), Err(c"This is not a path."));
        assert_eq!(choose(Mode::Save, at, "new"), Ok((clean(&folder.join("new")), false)));
        assert_eq!(choose(Mode::Save, at, "file"), Ok((file, true)));
        assert_eq!(choose(Mode::Save, at, "none/new"), Err(c"There is no such folder."));
        assert_eq!(choose(Mode::Folder, at, "inner"), Ok((clean(&folder.join("inner")), true)));
        assert_eq!(choose(Mode::Folder, at, "file"), Err(c"This is not a folder."));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
