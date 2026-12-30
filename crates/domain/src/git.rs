use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use unicode_normalization::is_nfc;

use crate::hash::ContentHash;
use crate::text::text_value;
use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GitNameError {
    #[error("a commit id is 40 or 64 lowercase hex digits")]
    CommitId,
    #[error("the branch name is empty or has a control character")]
    Branch,
    #[error("this is not a branch key")]
    Key,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommitId(String);

text_value!(CommitId, GitNameError);

impl CommitId {
    pub fn parse(raw: &str) -> Result<Self, GitNameError> {
        let is_hex = raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if is_hex && matches!(raw.len(), 40 | 64) {
            Ok(Self(raw.to_owned()))
        } else {
            Err(GitNameError::CommitId)
        }
    }

    pub fn short(&self) -> &str {
        &self.0[..7]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BranchName(String);

text_value!(BranchName, GitNameError);

impl BranchName {
    pub fn parse(raw: &str) -> Result<Self, GitNameError> {
        if raw.is_empty() || raw.contains(char::is_control) {
            Err(GitNameError::Branch)
        } else {
            Ok(Self(raw.to_owned()))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum BranchKey {
    Named(BranchName),
    Detached(CommitId),
    NoGit,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BranchDirectoryError {
    #[error("the branch name was too long for a directory, so only its hash is left")]
    Hashed,
    #[error("no branch is written this way")]
    NotABranch,
}

impl BranchKey {
    pub const MAX_DIRECTORY_BYTES: usize = 240;

    const NO_GIT: &'static str = "@nogit";
    const DETACHED: &'static str = "@detached-";
    const HASHED: &'static str = "@hash-";

    pub fn directory_name(&self) -> String {
        match self {
            Self::NoGit => Self::NO_GIT.to_owned(),
            Self::Detached(commit) => format!("{}{commit}", Self::DETACHED),
            Self::Named(name) => {
                let encoded = encode_branch(name.as_str());
                if encoded.len() > Self::MAX_DIRECTORY_BYTES {
                    format!("{}{}", Self::HASHED, ContentHash::of(encoded.as_bytes()))
                } else {
                    encoded
                }
            }
        }
    }

    pub fn from_directory_name(directory: &str) -> Result<Self, BranchDirectoryError> {
        if directory == Self::NO_GIT {
            return Ok(Self::NoGit);
        }
        if directory.starts_with(Self::HASHED) {
            return Err(BranchDirectoryError::Hashed);
        }
        let key = match directory.strip_prefix(Self::DETACHED) {
            Some(commit) => CommitId::parse(commit).ok().map(Self::Detached),
            None => decode_branch(directory)
                .and_then(|name| BranchName::parse(&name).ok())
                .map(Self::Named),
        };
        key.filter(|key| key.directory_name() == directory)
            .ok_or(BranchDirectoryError::NotABranch)
    }
}

fn encode_branch(name: &str) -> String {
    let keeps_thai = is_nfc(name);
    let mut encoded = String::with_capacity(name.len());
    for (index, character) in name.char_indices() {
        let is_kept = match character {
            'a'..='z' | '0'..='9' | '-' | '_' => true,
            '.' => index > 0,
            '\u{e00}'..='\u{e7f}' => keeps_thai,
            _ => false,
        };
        if is_kept {
            encoded.push(character);
        } else {
            let mut buffer = [0; 4];
            for byte in character.encode_utf8(&mut buffer).bytes() {
                encoded.push_str(&format!("%{byte:02x}"));
            }
        }
    }
    encoded
}

fn decode_branch(encoded: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut rest = encoded.as_bytes();
    while let [first, tail @ ..] = rest {
        rest = if *first == b'%' {
            let digits = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
            &tail[2..]
        } else {
            bytes.push(*first);
            tail
        };
    }
    String::from_utf8(bytes).ok()
}

impl fmt::Display for BranchKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => write!(f, "branch:{name}"),
            Self::Detached(commit) => write!(f, "commit:{commit}"),
            Self::NoGit => f.write_str("none"),
        }
    }
}

impl From<BranchKey> for String {
    fn from(key: BranchKey) -> Self {
        key.to_string()
    }
}

impl TryFrom<String> for BranchKey {
    type Error = GitNameError;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        raw.parse()
    }
}

impl FromStr for BranchKey {
    type Err = GitNameError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.split_once(':') {
            Some(("branch", name)) => BranchName::parse(name).map(Self::Named),
            Some(("commit", id)) => CommitId::parse(id).map(Self::Detached),
            None if raw == "none" => Ok(Self::NoGit),
            Some(_) | None => Err(GitNameError::Key),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub branch: BranchKey,
    pub commit: Option<CommitId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchInfo {
    pub name: BranchName,
    pub tip: CommitId,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RefLabel {
    Head,
    Branch(BranchName),
    Remote(BranchName),
    Tag(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    pub id: CommitId,
    pub parents: Vec<CommitId>,
    pub author: String,
    pub committed_at: Timestamp,
    pub summary: String,
    pub refs: Vec<RefLabel>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(raw: &str) -> BranchKey {
        BranchKey::Named(BranchName::parse(raw).unwrap())
    }

    #[test]
    fn every_branch_becomes_one_directory_and_back() {
        let commit = CommitId::parse(&"a1".repeat(20)).unwrap();
        for (key, directory) in [
            (named("main"), "main".to_owned()),
            (named("feat/checkout"), "feat%2fcheckout".to_owned()),
            (named("feat%2fcheckout"), "feat%252fcheckout".to_owned()),
            (named("Main"), "%4dain".to_owned()),
            (named("@nogit"), "%40nogit".to_owned()),
            (named(".hidden"), "%2ehidden".to_owned()),
            (named("งาน/ใหม่"), "งาน%2fใหม่".to_owned()),
            (named("caf\u{e9}"), "caf%c3%a9".to_owned()),
            (named("cafe\u{301}"), "cafe%cc%81".to_owned()),
            (BranchKey::NoGit, "@nogit".to_owned()),
            (
                BranchKey::Detached(commit.clone()),
                format!("@detached-{commit}"),
            ),
        ] {
            assert_eq!(key.directory_name(), directory);
            assert_eq!(BranchKey::from_directory_name(&directory), Ok(key.clone()));
            assert_eq!(key.to_string().parse(), Ok(key));
        }
    }

    #[test]
    fn two_branches_never_share_a_directory_on_a_mac() {
        let names = [
            "a",
            "A",
            "a/b",
            "a%2fb",
            "caf\u{e9}",
            "cafe\u{301}",
            "ß",
            "ss",
            "ſ",
            "s",
            "ก\u{e38}\u{e48}",
            "ก\u{e48}\u{e38}",
        ];
        let folded: std::collections::BTreeSet<String> = names
            .iter()
            .map(|name| {
                use unicode_normalization::UnicodeNormalization;
                named(name)
                    .directory_name()
                    .to_uppercase()
                    .nfd()
                    .collect::<String>()
            })
            .collect();
        assert_eq!(folded.len(), names.len());
    }

    #[test]
    fn a_very_long_branch_keeps_a_usable_directory() {
        let long = named(&"X".repeat(200));
        let directory = long.directory_name();
        assert!(directory.len() <= BranchKey::MAX_DIRECTORY_BYTES);
        assert_eq!(
            BranchKey::from_directory_name(&directory),
            Err(BranchDirectoryError::Hashed)
        );
        assert_ne!(directory, named(&"X".repeat(201)).directory_name());
    }

    #[test]
    fn a_foreign_directory_is_not_a_branch() {
        for directory in [
            "",
            "%2",
            "%zz",
            "a/b",
            "Main",
            "@detached-x",
            "a%2Fb",
            "%61",
        ] {
            assert_eq!(
                BranchKey::from_directory_name(directory),
                Err(BranchDirectoryError::NotABranch),
                "{directory}"
            );
        }
    }

    #[test]
    fn a_commit_id_is_full_length() {
        assert!(CommitId::parse(&"0".repeat(64)).is_ok());
        assert_eq!(CommitId::parse("a41c9e2"), Err(GitNameError::CommitId));
        assert_eq!(
            CommitId::parse(&"A".repeat(40)),
            Err(GitNameError::CommitId)
        );
        assert_eq!(
            CommitId::parse(&"ab".repeat(20)).unwrap().short(),
            "abababa"
        );
    }
}
