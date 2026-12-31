use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::{fs, io};

use pirap_domain::env_file::MAX_IMPORT_BYTES;
use pirap_domain::{ContentHash, ContentHasher, DocPath};

use crate::ignore_rules;
use crate::regular_file::{self, Links};
use crate::stamp::Stamp;

pub(super) const KEPT_BY_PIRAP: [&str; 3] = ["history", "drafts", ".state"];

const MOST_HASHED: u64 = MAX_IMPORT_BYTES as u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Content {
    Whole(ContentHash),
    StartOf { hash: ContentHash, size: u64 },
    Unreadable,
}

impl Content {
    pub(super) fn of(bytes: &[u8]) -> Self {
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        Self::read(bytes, size).unwrap_or(Self::Unreadable)
    }

    fn read(reader: impl Read, size: u64) -> io::Result<Self> {
        let mut start = reader.take(MOST_HASHED);
        let mut hasher = ContentHasher::default();
        let mut part = vec![0; 64 * 1024];
        loop {
            match start.read(&mut part) {
                Ok(0) => break,
                Ok(length) => hasher.add(&part[..length]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        let hash = hasher.finish();
        Ok(if size > MOST_HASHED {
            Self::StartOf { hash, size }
        } else {
            Self::Whole(hash)
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Fingerprint {
    stamp: Option<Stamp>,
    content: Content,
}

impl Fingerprint {
    pub(super) fn has_other_content_than(&self, other: &Self) -> bool {
        let may_differ_later = matches!(self.content, Content::StartOf { .. })
            && self.stamp.is_some()
            && other.stamp.is_some()
            && self.stamp != other.stamp;
        self.content != other.content || may_differ_later
    }

    pub(super) fn read(file: &Path, known: Option<&Self>, links: Links) -> Option<Self> {
        let metadata = match links {
            Links::Refuse => fs::symlink_metadata(file),
            Links::Follow => fs::metadata(file),
        };
        let metadata = match metadata {
            Ok(metadata) if metadata.is_file() => metadata,
            Ok(_) => return None,
            Err(error) if is_gone(&error) => return None,
            Err(_) => return Some(Self::unreadable()),
        };
        let stamp = Some(Stamp::of(&metadata));
        if let Some(known) = known
            && known.stamp == stamp
        {
            return Some(*known);
        }
        let content = regular_file::open_to_read(file, links)
            .and_then(|open| Content::read(open, metadata.len()));
        match content {
            Ok(content) => Some(Self { stamp, content }),
            Err(error) if is_gone(&error) => None,
            Err(_) => Some(Self::unreadable()),
        }
    }

    fn unreadable() -> Self {
        Self {
            stamp: None,
            content: Content::Unreadable,
        }
    }
}

fn is_gone(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

#[derive(Default)]
pub(super) struct KnownDocuments {
    files: BTreeMap<String, (DocPath, Fingerprint)>,
    ignore_files: IgnoreFiles,
}

pub(super) type IgnoreFiles = BTreeMap<PathBuf, Stamp>;

pub(super) struct DocumentScan {
    found: KnownDocuments,
    pub changed: Vec<DocPath>,
}

impl KnownDocuments {
    pub(super) fn expect(&mut self, file: &str, content: Option<Content>) {
        match (content, DocPath::from_any_file(file)) {
            (Some(content), Ok(path)) => {
                let fingerprint = Fingerprint {
                    stamp: None,
                    content,
                };
                self.files.insert(file.to_owned(), (path, fingerprint));
            }
            (None, _) => {
                self.files.remove(file);
            }
            (Some(_), Err(_)) => {}
        }
    }

    pub(super) fn scan(&self, pirap: &Path) -> io::Result<DocumentScan> {
        let mut found = Self::default();
        if !pirap.is_symlink() {
            self.scan_folder(pirap, "", &mut found)?;
        }
        let mut changed = BTreeSet::new();
        for (file, (path, now)) in &found.files {
            let is_same = self
                .files
                .get(file)
                .is_some_and(|(_, before)| !now.has_other_content_than(before));
            if !is_same {
                changed.insert(path.clone());
            }
        }
        for (file, (path, _)) in &self.files {
            if !found.files.contains_key(file) {
                changed.insert(path.clone());
            }
        }
        Ok(DocumentScan {
            found,
            changed: changed.into_iter().collect(),
        })
    }

    pub(super) fn ignore_files(&self) -> &IgnoreFiles {
        &self.ignore_files
    }

    pub(super) fn accept(&mut self, scan: DocumentScan) {
        *self = scan.found;
    }

    fn scan_folder(&self, folder: &Path, prefix: &str, found: &mut Self) -> io::Result<()> {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if is_gone(&error) => return Ok(()),
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let file = format!("{prefix}{name}");
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(error) if is_gone(&error) => continue,
                Err(error) => return Err(error),
            };
            if kind.is_dir() {
                if !KEPT_BY_PIRAP.contains(&file.as_str()) {
                    self.scan_folder(&entry.path(), &format!("{file}/"), found)?;
                }
                continue;
            }
            if name == ignore_rules::FILE {
                let stamp = Stamp::at(&entry.path());
                found
                    .ignore_files
                    .extend(stamp.map(|stamp| (entry.path(), stamp)));
            }
            let Ok(path) = DocPath::from_any_file(&file) else {
                continue;
            };
            let known = self.files.get(&file).map(|(_, fingerprint)| fingerprint);
            if let Some(fingerprint) = Fingerprint::read(&entry.path(), known, Links::Refuse) {
                found.files.insert(file, (path, fingerprint));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Endless(u64);

    impl Read for Endless {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            buffer.fill(b'x');
            self.0 += u64::try_from(buffer.len()).unwrap();
            Ok(buffer.len())
        }
    }

    #[test]
    fn a_very_large_file_is_read_only_to_the_limit() {
        let mut endless = Endless(0);
        let content = Content::read(&mut endless, u64::MAX).unwrap();
        assert_eq!(endless.0, MOST_HASHED);
        assert!(matches!(content, Content::StartOf { size: u64::MAX, .. }));
    }

    #[test]
    fn a_change_after_the_limit_is_still_a_change() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().canonicalize().unwrap();
        let file = folder.join("dev.yaml");
        let mut bytes = vec![b'x'; MAX_IMPORT_BYTES + 10];
        fs::write(&file, &bytes).unwrap();
        let first = Fingerprint::read(&file, None, Links::Refuse).unwrap();
        let own = Fingerprint {
            stamp: None,
            content: Content::of(&bytes),
        };
        assert!(!first.has_other_content_than(&own));
        *bytes.last_mut().unwrap() = b'y';
        fs::write(folder.join("new"), &bytes).unwrap();
        fs::rename(folder.join("new"), &file).unwrap();
        let second = Fingerprint::read(&file, Some(&first), Links::Refuse).unwrap();
        assert!(second.has_other_content_than(&first));
        let again = Fingerprint::read(&file, Some(&second), Links::Refuse).unwrap();
        assert!(!again.has_other_content_than(&second));
    }
}
