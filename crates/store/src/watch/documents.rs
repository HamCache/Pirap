use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::{fs, io};

use pirap_domain::{ContentHash, DocPath};

pub(super) const KEPT_BY_PIRAP: [&str; 3] = ["history", "drafts", ".state"];

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    inode: u64,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Stamp {
    fn of(metadata: &fs::Metadata) -> Self {
        Self {
            inode: metadata.ino(),
            size: metadata.size(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Content {
    Hash(ContentHash),
    Unreadable,
}

#[derive(Clone, Copy)]
pub(super) struct Fingerprint {
    stamp: Option<Stamp>,
    content: Content,
}

impl Fingerprint {
    fn written_by_pirap(hash: ContentHash) -> Self {
        Self {
            stamp: None,
            content: Content::Hash(hash),
        }
    }

    pub(super) fn has_other_content_than(&self, other: &Self) -> bool {
        self.content != other.content
    }

    pub(super) fn read(file: &Path, known: Option<&Self>) -> Option<Self> {
        let metadata = match fs::metadata(file) {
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
        match fs::read(file) {
            Ok(bytes) => Some(Self {
                stamp,
                content: Content::Hash(ContentHash::of(&bytes)),
            }),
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
pub(super) struct KnownDocuments(BTreeMap<String, (DocPath, Fingerprint)>);

pub(super) struct DocumentScan {
    found: KnownDocuments,
    pub changed: Vec<DocPath>,
}

impl KnownDocuments {
    pub(super) fn expect(&mut self, file: &str, hash: Option<ContentHash>) {
        match (hash, DocPath::from_any_file(file)) {
            (Some(hash), Ok(path)) => {
                let fingerprint = Fingerprint::written_by_pirap(hash);
                self.0.insert(file.to_owned(), (path, fingerprint));
            }
            (None, _) => {
                self.0.remove(file);
            }
            (Some(_), Err(_)) => {}
        }
    }

    pub(super) fn scan(&self, pirap: &Path) -> io::Result<DocumentScan> {
        let mut found = Self::default();
        self.scan_folder(pirap, "", &mut found)?;
        let mut changed = BTreeSet::new();
        for (file, (path, now)) in &found.0 {
            let is_same = self
                .0
                .get(file)
                .is_some_and(|(_, before)| !now.has_other_content_than(before));
            if !is_same {
                changed.insert(path.clone());
            }
        }
        for (file, (path, _)) in &self.0 {
            if !found.0.contains_key(file) {
                changed.insert(path.clone());
            }
        }
        Ok(DocumentScan {
            found,
            changed: changed.into_iter().collect(),
        })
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
            let Ok(path) = DocPath::from_any_file(&file) else {
                continue;
            };
            let known = self.0.get(&file).map(|(_, fingerprint)| fingerprint);
            if let Some(fingerprint) = Fingerprint::read(&entry.path(), known) {
                found.0.insert(file, (path, fingerprint));
            }
        }
        Ok(())
    }
}
