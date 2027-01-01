#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod files;

use std::fs;
use std::num::NonZeroU32;

use files::{branch, dev, git, mode, new_repository, open, snapshot, temporary, write};
use pirap_application::ports::{DocumentStore, NotPrivate, StoreError};
use pirap_domain::{FormatVersion, LabelledNames, LabelsOfBranches, VarName};

const FILE: &str = "pirap/.state/labels.yaml";

fn names(name: &str) -> LabelledNames {
    let name = VarName::parse(name).unwrap();
    LabelledNames::from([(dev(), [name].into())])
}

fn put(
    documents: &dyn DocumentStore,
    on: &str,
    names: &LabelledNames,
) -> Result<LabelsOfBranches, StoreError> {
    documents.change_labels(&|labels| labels.put(branch(on), names.clone()))
}

#[test]
fn two_windows_keep_the_labels_of_each_other() {
    let folder = temporary();
    let (one, two) = (open(folder.path()), open(folder.path()));
    assert_eq!(one.documents.load_labels(), Ok(LabelsOfBranches::default()));
    put(&one.documents, "branch:main", &names("a")).unwrap();
    let both = put(&two.documents, "branch:feat/x", &names("b")).unwrap();
    assert_eq!(both.of(&branch("branch:main")), Some(&names("a")));
    assert_eq!(both.of(&branch("branch:feat/x")), Some(&names("b")));
    assert_eq!(one.documents.load_labels(), Ok(both));
    assert_eq!(mode(&folder.path().join(FILE)), 0o600);
}

#[test]
fn a_change_that_changes_nothing_writes_nothing() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    put(&documents, "branch:main", &LabelledNames::new()).unwrap();
    assert!(!folder.path().join(FILE).exists());
}

#[test]
fn a_list_of_labels_that_does_not_parse_is_kept_aside() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let file = folder.path().join(FILE);
    write(&file, "labels: [");
    assert_eq!(documents.load_labels(), Ok(LabelsOfBranches::default()));
    let written = put(&documents, "branch:main", &names("a")).unwrap();
    assert_eq!(documents.load_labels(), Ok(written));
    let aside = folder.path().join("pirap/.state/labels.unreadable-1.yaml");
    assert_eq!(fs::read_to_string(&aside).unwrap(), "labels: [");
    put(&documents, "branch:main", &names("b")).unwrap();
    assert_eq!(fs::read_to_string(aside).unwrap(), "labels: [");
}

#[test]
fn labels_that_break_twice_keep_both_old_texts() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let broken = ["labels: [first", "labels: [second"];
    for text in broken {
        write(&folder.path().join(FILE), text);
        put(&documents, "branch:main", &names("a")).unwrap();
    }
    let files = fs::read_dir(folder.path().join("pirap/.state")).unwrap();
    let texts: Vec<String> = files
        .filter_map(|file| fs::read_to_string(file.unwrap().path()).ok())
        .collect();
    for text in broken {
        assert!(texts.iter().any(|kept| kept == text), "{text} is lost");
    }
}

#[test]
fn a_list_of_labels_in_a_newer_format_keeps_every_byte() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    put(&documents, "branch:main", &names("a")).unwrap();
    write(
        &folder.path().join(FILE),
        "pirap: 9\r\nlabels: {a: 1}\n# end",
    );
    let before = snapshot(folder.path());
    let newer = StoreError::NewerFormat {
        file: ".state/labels.yaml".to_owned(),
        needed: FormatVersion::new(NonZeroU32::new(9).unwrap()),
    };
    assert_eq!(documents.load_labels(), Err(newer.clone()));
    let written = put(&documents, "branch:main", &names("b"));
    assert_eq!(written, Err(newer));
    assert_eq!(snapshot(folder.path()), before);
}

#[test]
fn labels_are_not_written_to_a_file_that_git_tracks() {
    let folder = temporary();
    new_repository(folder.path());
    let documents = open(folder.path()).documents;
    write(&folder.path().join(FILE), "");
    git(folder.path(), &["add", "--force", FILE]);
    let refused = StoreError::NotPrivate {
        file: FILE.to_owned(),
        reason: NotPrivate::TrackedByGit,
    };
    let written = put(&documents, "branch:main", &names("a"));
    assert_eq!(written, Err(refused));
}

#[test]
fn two_windows_that_write_at_once_lose_nothing() {
    let folder = temporary();
    let write_all = |window: &str| {
        let documents = open(folder.path()).documents;
        for number in 0..20 {
            let on = format!("branch:{window}{number}");
            put(&documents, &on, &names("a")).unwrap();
        }
    };
    std::thread::scope(|scope| {
        scope.spawn(|| write_all("one"));
        scope.spawn(|| write_all("two"));
    });
    let labels = open(folder.path()).documents.load_labels().unwrap();
    assert_eq!(labels.branches().count(), 40);
}
