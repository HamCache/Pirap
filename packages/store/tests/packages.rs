#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod files;

use std::fs;
use std::path::PathBuf;

use files::{git, new_repository, open, temporary, write};
use pirap_application::ports::{DocumentStore as _, PackageStore as _, StoreError};
use pirap_domain::{LockedPackage, PackageChecksum, PackageDependencies, PackageId, PackageLock};
use pirap_store::AppFolder;

const FILE: &str = "pirap/packages.lock.yaml";

fn id(text: &str) -> PackageId {
    text.parse().unwrap()
}

fn only_archive(app: &std::path::Path) -> PathBuf {
    let mut files = fs::read_dir(app.join("packages")).unwrap();
    let file = files.next().unwrap().unwrap().path();
    assert!(files.next().is_none());
    file
}

#[test]
fn a_kept_archive_is_found_by_its_checksum_until_somebody_changes_it() {
    let folder = tempfile::tempdir().unwrap();
    let app = AppFolder::at(folder.path());
    let checksum = PackageChecksum::of(b"an archive");
    assert_eq!(app.find(&checksum), Ok(None));
    app.keep(b"an archive").unwrap();
    assert_eq!(app.find(&checksum), Ok(Some(b"an archive".to_vec())));
    assert_eq!(app.find(&PackageChecksum::of(b"another")), Ok(None));
    fs::write(only_archive(folder.path()), b"an Archive").unwrap();
    assert_eq!(app.find(&checksum), Ok(None));
    app.keep(b"an archive").unwrap();
    assert_eq!(app.find(&checksum), Ok(Some(b"an archive".to_vec())));
    let file = fs::File::create(only_archive(folder.path())).unwrap();
    file.set_len(60_000_000).unwrap();
    assert_eq!(app.find(&checksum), Ok(None));
}

fn lock() -> PackageLock {
    let needs = PackageDependencies::from([("b".to_owned(), id("npm:@x/b@2.0.0-rc.1"))]);
    [
        (
            id("npm:a@1.0.0"),
            LockedPackage {
                checksum: PackageChecksum::of(b"a"),
                size: 1234,
                dependencies: needs,
            },
        ),
        (
            id("npm:@x/b@2.0.0-rc.1"),
            LockedPackage {
                checksum: PackageChecksum::of(b"b"),
                size: 5,
                dependencies: PackageDependencies::new(),
            },
        ),
    ]
    .into_iter()
    .collect()
}

#[test]
fn the_lock_file_is_a_shared_file_that_git_takes_and_gives_back_what_was_written() {
    let folder = temporary();
    new_repository(folder.path());
    let workspace = open(folder.path());
    let documents = &workspace.documents;
    assert_eq!(documents.load_package_lock(), Ok(PackageLock::default()));
    documents.change_package_lock(&|_| {}).unwrap();
    let file = folder.path().join(FILE);
    assert!(!file.exists());
    let written = documents.change_package_lock(&|saved| *saved = lock());
    assert_eq!(written, Ok(lock()));
    assert_eq!(documents.load_package_lock(), Ok(lock()));
    let text = fs::read_to_string(&file).unwrap();
    for part in [
        "pirap: 1",
        "npm:a@1.0.0",
        "checksum: sha512-",
        "size: 1234",
        "npm:@x/b@2.0.0-rc.1",
    ] {
        assert!(text.contains(part), "{part} in {text}");
    }
    let untracked = git(folder.path(), &["status", "--porcelain", "-uall"]);
    assert!(untracked.contains(FILE), "{untracked}");
}

#[test]
fn a_lock_file_that_cannot_be_read_is_told_and_stays_as_it_is() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    for broken in [
        "<<<<<<< HEAD\npirap: 1\n",
        "pirap: 1\npackages:\n  npm:a@^1:\n    checksum: sha512-x\n    size: 1\n",
        "pirap: 1\npackages:\n  \"npm:a@1.0.0\":\n    checksum: sha1-x\n    size: 1\n",
    ] {
        write(&folder.path().join(FILE), broken);
        let refused = documents.change_package_lock(&|saved| *saved = lock());
        assert!(
            matches!(&refused, Err(StoreError::Parse { file, .. }) if file == "packages.lock.yaml"),
            "{refused:?}"
        );
        assert_eq!(
            fs::read_to_string(folder.path().join(FILE)).unwrap(),
            broken
        );
    }
}
