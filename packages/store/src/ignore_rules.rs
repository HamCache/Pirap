use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use crate::disk::{Disk, if_present};
use crate::git;
use crate::lock::FileLock;
use crate::regular_file::{self, Links};

pub(crate) const FILE: &str = ".gitignore";

const PRIVATE: [&str; 5] = [
    "**/*.secret",
    "**/*.local",
    "history/",
    "drafts/",
    ".state/",
];

const INNER: [&str; 6] = [
    "/.gitignore",
    "*.secret",
    "*.local",
    "/history/",
    "/drafts/",
    "/.state/",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UserRules {
    MayComeAfter,
    MustComeBefore,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryRules {
    pub file: PathBuf,
    pub lines: Vec<Vec<u8>>,
}

impl RepositoryRules {
    pub fn for_workspace(root: &Path) -> Option<Self> {
        let repository = root.ancestors().find(|folder| is_repository(folder))?;
        let folder = root.strip_prefix(repository).ok()?;
        let spellings = if folder.as_os_str().is_ascii() {
            vec![folder.to_owned()]
        } else {
            git::git_spellings(repository, folder)
        };
        let mut lines = Vec::new();
        for folder in &spellings {
            let pirap = pattern_of(folder)?;
            let rules = PRIVATE.iter().map(|rule| [&pirap, rule.as_bytes()]);
            lines.extend(rules.map(|rule| rule.concat()));
        }
        Some(Self {
            file: repository.join(FILE),
            lines,
        })
    }

    pub(crate) fn write_missing(&self, disk: &dyn Disk) -> io::Result<()> {
        let is_link = if_present(fs::symlink_metadata(&self.file))?
            .is_some_and(|metadata| metadata.is_symlink());
        if is_link {
            return Ok(());
        }
        append_missing(disk, &self.file, &self.lines, UserRules::MayComeAfter)
    }
}

pub(crate) fn protect_folder(disk: &dyn Disk, file: &Path) -> io::Result<()> {
    let lines: Vec<Vec<u8>> = INNER.map(|line| line.as_bytes().to_vec()).into();
    append_missing(disk, file, &lines, UserRules::MustComeBefore)
}

fn pattern_of(workspace: &Path) -> Option<Vec<u8>> {
    let mut pattern = b"/".to_vec();
    for part in workspace.components() {
        let Component::Normal(name) = part else {
            return None;
        };
        pattern.extend(escaped(name.as_bytes())?);
        pattern.push(b'/');
    }
    pattern.extend(b"pirap/");
    Some(pattern)
}

fn is_repository(folder: &Path) -> bool {
    let git = folder.join(".git");
    if git.is_dir() {
        return git.join("HEAD").exists();
    }
    let mut start = [0; 7];
    regular_file::open_to_read(&git, Links::Follow)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == *b"gitdir:")
}

fn escaped(name: &[u8]) -> Option<Vec<u8>> {
    if name.contains(&b'\n') || name.ends_with(b"\r") {
        return None;
    }
    let mut pattern = Vec::with_capacity(name.len());
    for byte in name {
        if br"\*?[]!# ".contains(byte) {
            pattern.push(b'\\');
        }
        pattern.push(*byte);
    }
    Some(pattern)
}

fn append_missing(
    disk: &dyn Disk,
    path: &Path,
    wanted: &[Vec<u8>],
    user_rules: UserRules,
) -> io::Result<()> {
    if let Some(existing) = if_present(regular_file::read(path, Links::Refuse))?
        && missing(&existing, wanted, user_rules).is_empty()
    {
        return Ok(());
    }
    let mut file = regular_file::open(
        path,
        OpenOptions::new().read(true).append(true).create(true),
        Links::Refuse,
    )?;
    let _lock = FileLock::wait_for(file.try_clone()?, File::try_lock)?;
    let mut existing = Vec::new();
    file.read_to_end(&mut existing)?;
    let missing = missing(&existing, wanted, user_rules);
    if missing.is_empty() {
        return Ok(());
    }
    let addition = addition(&existing, &missing);
    if let Err(error) = disk.write_all(&mut file, &addition) {
        file.set_len(u64::try_from(existing.len()).map_err(|_| ErrorKind::FileTooLarge)?)?;
        return Err(error);
    }
    file.sync_all()
}

fn addition(existing: &[u8], missing: &[&[u8]]) -> Vec<u8> {
    let first_line_end = existing.iter().position(|byte| *byte == b'\n');
    let line_end: &[u8] = match first_line_end {
        Some(end) if existing[..end].ends_with(b"\r") => b"\r\n",
        Some(_) | None => b"\n",
    };
    let mut text = Vec::new();
    if !existing.is_empty() && !existing.ends_with(b"\n") {
        text.extend(line_end);
    }
    for line in missing {
        text.extend(*line);
        text.extend(line_end);
    }
    text
}

fn missing<'a>(existing: &[u8], wanted: &'a [Vec<u8>], user_rules: UserRules) -> Vec<&'a [u8]> {
    let existing = existing
        .strip_prefix("\u{feff}".as_bytes())
        .unwrap_or(existing);
    let lines: Vec<&[u8]> = existing
        .split(|byte| *byte == b'\n')
        .map(as_git_reads)
        .collect();
    let last_exception = lines.iter().rposition(|line| line.starts_with(b"!"));
    wanted
        .iter()
        .map(Vec::as_slice)
        .filter(|wanted| {
            let last = lines.iter().rposition(|line| line == wanted);
            match user_rules {
                UserRules::MayComeAfter => last.is_none(),
                UserRules::MustComeBefore => last.is_none() || last < last_exception,
            }
        })
        .collect()
}

fn as_git_reads(line: &[u8]) -> &[u8] {
    let mut line = line.strip_suffix(b"\r").unwrap_or(line);
    while let Some(shorter) = line.strip_suffix(b" ") {
        line = shorter;
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted() -> Vec<Vec<u8>> {
        vec![b"a".to_vec(), b"b".to_vec()]
    }

    fn after(existing: &str, user_rules: UserRules) -> String {
        let wanted = wanted();
        let missing = missing(existing.as_bytes(), &wanted, user_rules);
        let mut text = existing.as_bytes().to_vec();
        text.extend(addition(existing.as_bytes(), &missing));
        String::from_utf8(text).unwrap()
    }

    #[test]
    fn only_missing_lines_are_added_in_the_line_endings_of_the_file() {
        for (existing, expected) in [
            ("", "a\nb\n"),
            ("x", "x\na\nb\n"),
            ("x\n", "x\na\nb\n"),
            ("x\r\ny", "x\r\ny\r\na\r\nb\r\n"),
            ("b\nx\n", "b\nx\na\n"),
            ("\u{feff}a\r\nb  \r\n", "\u{feff}a\r\nb  \r\n"),
            ("#a\n b\n", "#a\n b\na\nb\n"),
            ("b\r", "b\r\na\n"),
            ("a\t\nb\u{c}\n", "a\t\nb\u{c}\na\nb\n"),
            ("a\\ \nb\r\r\n", "a\\ \nb\r\r\na\nb\n"),
        ] {
            assert_eq!(after(existing, UserRules::MayComeAfter), expected);
        }
    }

    #[test]
    fn an_exception_cannot_open_the_inner_layer() {
        let existing = "a\nb\n!a\n";
        assert_eq!(after(existing, UserRules::MayComeAfter), existing);
        let closed = after(existing, UserRules::MustComeBefore);
        assert_eq!(closed, "a\nb\n!a\na\nb\n");
        assert_eq!(after(&closed, UserRules::MustComeBefore), closed);
    }

    #[test]
    fn a_folder_name_cannot_become_a_pattern() {
        assert_eq!(
            escaped("a [b]*#!\\ก".as_bytes()).unwrap(),
            "a\\ \\[b\\]\\*\\#\\!\\\\ก".as_bytes()
        );
        assert_eq!(escaped(b"a\nb"), None);
    }
}
