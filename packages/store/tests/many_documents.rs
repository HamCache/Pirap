#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod files;

use std::collections::BTreeSet;
use std::fs::{self, File, Permissions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use files::{
    FailingFolderSync, git, new_repository, open, open_on, path, private_files_in_index, snapshot,
    temporary, token, write,
};
use pirap_application::ports::{
    AsRead, DocumentStore, ManyChanges, NewContent, NewText, PrivateFiles, PrivateValues,
    SecretChanges, StoreError,
};
use pirap_application::save_guard;
use pirap_application::testing::MemoryDocuments;
use pirap_domain::{DocPath, Document, Group, LocalMap, SecretMap, SecretValue, VarName};
use pirap_store::{Disk, RealDisk};
use tempfile::TempDir;

const REQUEST: &str = "pirap: 1\n# by hand\nmethod: POST\nurl: 'http://a.test'\n";
const USERS: &str = "pirap: 1\nname: Users # ours\norder:\n- list.yaml\n";

fn create() -> DocPath {
    path("collections/orders/new/create.yaml")
}

fn moved() -> DocPath {
    path("collections/users/deep/create.yaml")
}

fn users() -> DocPath {
    path("collections/users/collection.yaml")
}

fn fill(folder: &Path) {
    let pirap = folder.join("pirap");
    write(&pirap.join(create().as_str()), REQUEST);
    write(&pirap.join(users().as_str()), USERS);
    let secret = "pirap: 1\nsecrets:\n  variables/api_token: hunter2\n";
    write(&pirap.join(create().secret_file()), secret);
    let local = "pirap: 1\nvalues:\n  order_id: '7'\n";
    write(&pirap.join(create().local_file()), local);
    open(folder).documents.list_drafts().unwrap();
}

fn as_read(documents: &dyn DocumentStore, path: &DocPath) -> AsRead {
    let loaded = documents.load(path).unwrap();
    AsRead {
        path: path.clone(),
        hash: loaded.hash,
        private: PrivateValues {
            secrets: loaded.secrets,
            locals: loaded.locals,
        },
    }
}

fn a_move(documents: &dyn DocumentStore, private: PrivateFiles) -> ManyChanges {
    let source = as_read(documents, &create());
    let Document::Collection(group) = documents.load(&users()).unwrap().document else {
        panic!("a collection is read");
    };
    let group = Group {
        order: vec!["deep".to_owned(), "list.yaml".to_owned()],
        ..group
    };
    let cleared = save_guard::clear(Document::Collection(group));
    ManyChanges {
        writes: vec![
            NewContent {
                path: users(),
                text: NewText::Written(Box::new(cleared)),
                secrets: SecretMap::from([(token(), SecretValue::new("carried"))]),
                locals: LocalMap::new(),
                as_open_as: None,
                beside: PrivateValues::default(),
            },
            NewContent {
                path: moved(),
                text: NewText::CopyOf(create()),
                secrets: source.private.secrets.clone(),
                locals: source.private.locals.clone(),
                as_open_as: Some(create()),
                beside: PrivateValues::default(),
            },
        ],
        as_read: vec![source, as_read(documents, &users())],
        removals: vec![(create(), private)],
    }
}

#[test]
fn a_moved_document_takes_its_private_files_and_comes_back_byte_for_byte() {
    let folder = temporary();
    fill(folder.path());
    let documents = open(folder.path()).documents;
    let before = snapshot(folder.path());
    let undo = documents
        .change_many(a_move(&documents, PrivateFiles::Remove))
        .unwrap();
    let pirap = folder.path().join("pirap");
    for private in [moved().secret_file(), moved().local_file()] {
        let mode = files::mode(&pirap.join(&private));
        assert_eq!(mode, 0o600, "{private} was never read by others");
    }
    assert_eq!(
        fs::read_to_string(pirap.join(moved().as_str())).unwrap(),
        REQUEST
    );
    let loaded = documents.load(&moved()).unwrap();
    assert_eq!(loaded.secrets[&token()].expose(), "hunter2");
    assert_eq!(
        loaded.locals[&VarName::parse("order_id").unwrap()].text(),
        "7"
    );
    assert_eq!(
        fs::read_to_string(pirap.join(users().as_str())).unwrap(),
        "pirap: 1\nname: Users # ours\norder:\n- deep\n- list.yaml\n"
    );
    assert!(!pirap.join("collections/orders").exists());
    assert!(files_in_tmp(folder.path()).is_empty());

    undo.put_back().unwrap();
    assert_eq!(snapshot(folder.path()), before);
    assert!(!pirap.join("collections/users/deep").exists());
    assert!(files_in_tmp(folder.path()).is_empty());
}

fn files_in_tmp(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder.join("pirap/.state/tmp")).unwrap();
    entries
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn an_undo_after_another_change_is_refused_and_overwrites_nothing() {
    for changed in [
        moved().to_string(),
        users().secret_file(),
        create().to_string(),
    ] {
        let folder = temporary();
        fill(folder.path());
        let documents = open(folder.path()).documents;
        let changes = a_move(&documents, PrivateFiles::Remove);
        let undo = documents.change_many(changes).unwrap();
        let text = "pirap: 1\nsecrets: {}\nurl: http://b.test\n";
        write(&folder.path().join("pirap").join(&changed), text);
        let before = snapshot(folder.path());
        let refused = undo.put_back();
        assert!(
            matches!(refused, Err(StoreError::Conflict { .. })),
            "{changed}"
        );
        assert_eq!(snapshot(folder.path()), before, "{changed}");
    }
}

#[test]
fn a_private_file_that_appeared_at_the_new_place_stops_the_undo() {
    for file in [moved().secret_file(), moved().local_file()] {
        let folder = temporary();
        fill(folder.path());
        let pirap = folder.path().join("pirap");
        for private in [create().secret_file(), create().local_file()] {
            fs::remove_file(pirap.join(private)).unwrap();
        }
        let documents = open(folder.path()).documents;
        let changes = a_move(&documents, PrivateFiles::Remove);
        let undo = documents.change_many(changes).unwrap();
        write(&pirap.join(&file), "pirap: 1\n");
        let before = snapshot(folder.path());
        let refused = undo.put_back();
        assert!(
            matches!(refused, Err(StoreError::Conflict { .. })),
            "{file}"
        );
        assert_eq!(snapshot(folder.path()), before, "{file}");
    }
}

#[test]
fn a_moved_document_stays_as_open_as_the_user_set_it() {
    let folder = temporary();
    fill(folder.path());
    let pirap = folder.path().join("pirap");
    let (old, new) = (pirap.join(create().as_str()), pirap.join(moved().as_str()));
    fs::set_permissions(&old, Permissions::from_mode(0o640)).unwrap();
    let documents = open(folder.path()).documents;
    let changes = a_move(&documents, PrivateFiles::Remove);
    let undo = documents.change_many(changes).unwrap();
    assert_eq!(files::mode(&new), 0o640);
    undo.put_back().unwrap();
    assert_eq!(files::mode(&old), 0o640);
}

#[derive(Debug)]
struct EditedBeforeTheFailure {
    file: PathBuf,
}

impl Disk for EditedBeforeTheFailure {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        RealDisk.write_all(file, bytes)
    }

    fn sync_folder(&self, folder: &Path) -> io::Result<()> {
        if folder.ends_with("users/deep") && self.file.exists() {
            fs::write(&self.file, THEIRS)?;
            return Err(ErrorKind::Other.into());
        }
        RealDisk.sync_folder(folder)
    }
}

#[test]
fn an_edit_of_a_file_that_was_just_written_is_kept_when_the_rest_goes_back() {
    let folder = temporary();
    fill(folder.path());
    let file = folder.path().join("pirap").join(moved().as_str());
    let disk = Arc::new(EditedBeforeTheFailure { file: file.clone() });
    let documents = open_on(folder.path(), disk).documents;
    let changes = a_move(&documents, PrivateFiles::Remove);
    let before = snapshot(folder.path());
    assert!(documents.change_many(changes).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), THEIRS);
    fs::remove_file(&file).unwrap();
    assert_eq!(snapshot(folder.path()), before);
}

#[test]
fn nothing_is_written_over_a_file_that_changed_or_is_in_the_way() {
    let in_the_way = [
        (create().to_string(), "url: http://b.test\n"),
        (
            create().secret_file(),
            "secrets:\n  variables/api_token: new\n",
        ),
        (users().to_string(), "name: Others\n"),
        (
            users().secret_file(),
            "secrets:\n  variables/api_token: other\n",
        ),
        (moved().to_string(), "url: http://b.test\n"),
        (moved().secret_file(), "secrets: {}\n"),
        (moved().local_file(), "values: {}\n"),
    ];
    for (file, text) in in_the_way {
        let folder = temporary();
        fill(folder.path());
        let documents = open(folder.path()).documents;
        let changes = a_move(&documents, PrivateFiles::Remove);
        write(&folder.path().join("pirap").join(&file), text);
        let before = snapshot(folder.path());
        let refused = documents.change_many(changes).map(|_| ());
        assert!(
            matches!(refused, Err(StoreError::Conflict { .. })),
            "{file}"
        );
        assert_eq!(snapshot(folder.path()), before, "{file}");
    }
}

#[derive(Debug, Default)]
struct FullAt {
    left: AtomicUsize,
}

impl Disk for FullAt {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        let count_down = |left: usize| left.checked_sub(1);
        let order = Ordering::SeqCst;
        if self.left.try_update(order, order, count_down) == Ok(1) {
            RealDisk.write_all(file, &bytes[..bytes.len() / 2])?;
            return Err(ErrorKind::StorageFull.into());
        }
        RealDisk.write_all(file, bytes)
    }
}

#[test]
fn a_disk_that_fills_up_at_any_write_leaves_every_file_as_it_was() {
    let mut failures = 0;
    for number in 1.. {
        let folder = temporary();
        fill(folder.path());
        let disk = Arc::new(FullAt::default());
        let documents = open_on(folder.path(), disk.clone()).documents;
        let changes = a_move(&documents, PrivateFiles::Remove);
        let before = snapshot(folder.path());
        disk.left.store(number, Ordering::SeqCst);
        match documents.change_many(changes) {
            Ok(_) => break,
            Err(error) => assert_eq!(error, StoreError::DiskFull),
        }
        assert_eq!(snapshot(folder.path()), before, "write {number}");
        assert!(!folder.path().join("pirap/collections/users/deep").exists());
        failures += 1;
    }
    assert!(failures >= 6, "{failures}");
}

#[derive(Debug)]
struct EditedDuringTheWork {
    file: PathBuf,
    is_awake: AtomicBool,
}

impl Disk for EditedDuringTheWork {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        if self.is_awake.swap(false, Ordering::SeqCst) {
            fs::write(&self.file, THEIRS)?;
        }
        RealDisk.write_all(file, bytes)
    }
}

const THEIRS: &str = "url: http://b.test\n";

#[test]
fn an_edit_in_the_middle_of_the_work_is_kept_and_everything_goes_back() {
    let folder = temporary();
    fill(folder.path());
    let disk = Arc::new(EditedDuringTheWork {
        file: folder.path().join("pirap").join(create().as_str()),
        is_awake: AtomicBool::new(false),
    });
    let documents = open_on(folder.path(), disk.clone()).documents;
    let changes = a_move(&documents, PrivateFiles::Remove);
    fs::write(&disk.file, THEIRS).unwrap();
    let expected = snapshot(folder.path());
    fs::write(&disk.file, REQUEST).unwrap();
    disk.is_awake.store(true, Ordering::SeqCst);
    let refused = documents.change_many(changes).map(|_| ());
    assert!(matches!(refused, Err(StoreError::Conflict { .. })));
    assert_eq!(snapshot(folder.path()), expected);
}

#[test]
fn a_folder_that_cannot_be_written_or_synced_leaves_every_file_as_it_was() {
    let in_a_closed_folder = [
        ("collections/orders/new", create().as_str().to_owned()),
        ("collections/users", "collections/users/deep".to_owned()),
    ];
    for (read_only, named) in in_a_closed_folder {
        let folder = temporary();
        fill(folder.path());
        let documents = open(folder.path()).documents;
        let changes = a_move(&documents, PrivateFiles::Remove);
        let before = snapshot(folder.path());
        let closed = folder.path().join("pirap").join(read_only);
        fs::set_permissions(&closed, Permissions::from_mode(0o555)).unwrap();
        let refused = documents.change_many(changes).map(|_| ());
        fs::set_permissions(&closed, Permissions::from_mode(0o755)).unwrap();
        let Err(StoreError::Permission(file)) = refused else {
            panic!("{refused:?}");
        };
        assert!(file.ends_with(&named), "{file:?}");
        assert_eq!(snapshot(folder.path()), before, "{read_only}");
    }
    let folder = temporary();
    fill(folder.path());
    let disk = Arc::new(FailingFolderSync::default());
    let documents = open_on(folder.path(), disk.clone()).documents;
    let changes = a_move(&documents, PrivateFiles::Remove);
    let before = snapshot(folder.path());
    disk.fail_at(2);
    assert!(documents.change_many(changes).is_err());
    assert_eq!(snapshot(folder.path()), before);
}

#[test]
fn private_values_that_another_branch_needs_stay_where_they_were() {
    let folder = temporary();
    new_repository(folder.path());
    fill(folder.path());
    let documents = open(folder.path()).documents;
    git(folder.path(), &["add", "-A"]);
    git(folder.path(), &["commit", "--quiet", "-m", "all"]);
    git(folder.path(), &["switch", "--quiet", "-c", "other"]);
    let changes = a_move(&documents, PrivateFiles::Keep);
    documents.change_many(changes).unwrap();
    let kept = documents.load_private_values(&create()).unwrap();
    assert_eq!(kept.secrets[&token()].expose(), "hunter2");
    assert_eq!(kept.locals.len(), 1);
    assert!(documents.load(&create()).is_err());
    assert_eq!(private_files_in_index(folder.path()), Vec::<String>::new());
}

#[test]
fn every_document_that_another_branch_has_is_found_at_once() {
    use pirap_application::ports::GitReader;
    let folder = temporary();
    let workspace = folder.path().join("apps/Café ร้าน");
    new_repository(folder.path());
    let pirap = workspace.join("pirap");
    write(&pirap.join("collections/orders/create.yaml"), REQUEST);
    write(&pirap.join("collections/orders/สร้าง é.yaml"), REQUEST);
    git(folder.path(), &["add", "-A"]);
    git(folder.path(), &["commit", "--quiet", "-m", "all"]);
    git(folder.path(), &["switch", "--quiet", "-c", "other"]);
    let reader = open(&workspace).git;
    let asked = [
        "collections/orders/Create.yaml",
        "collections/orders/สร้าง é.yaml",
        "collections/orders/gone.yaml",
        "collections/orders/collection.yaml",
    ]
    .map(path);
    let found = reader.on_other_branches(&asked).unwrap();
    assert_eq!(found, asked[..2].iter().cloned().collect::<BTreeSet<_>>());
    for document in &asked {
        let is_there = reader.is_on_another_branch(document).unwrap();
        assert_eq!(is_there, found.contains(document), "{document}");
    }
}

fn both_kinds_of_documents() -> Vec<(&'static str, Option<TempDir>, Arc<dyn DocumentStore>)> {
    let request = Document::Request(Box::default());
    let group = Document::Collection(Group {
        order: vec!["list.yaml".to_owned()],
        ..Group::default()
    });
    let in_memory = MemoryDocuments::with([(create(), request), (users(), group)]);
    let folder = temporary();
    let pirap = folder.path().join("pirap");
    write(&pirap.join(create().as_str()), REQUEST);
    write(&pirap.join(users().as_str()), USERS);
    let on_disk = open(folder.path()).documents;
    vec![
        ("in memory", None, Arc::new(in_memory)),
        ("on disk", Some(folder), Arc::new(on_disk)),
    ]
}

fn save_a_token(documents: &dyn DocumentStore, path: &DocPath) {
    let changes = SecretChanges {
        set: SecretMap::from([(token(), SecretValue::new("typed-later"))]),
        ..SecretChanges::default()
    };
    documents.change_secrets(path, changes).unwrap();
}

#[test]
fn a_token_saved_after_a_move_is_never_left_without_its_document() {
    for (kind, _folder, documents) in both_kinds_of_documents() {
        let mut changes = a_move(&*documents, PrivateFiles::Remove);
        changes.writes[0].secrets = SecretMap::new();
        let undo = documents.change_many(changes).unwrap();
        save_a_token(&*documents, &users());
        save_a_token(&*documents, &moved());
        let refused = undo.put_back();
        assert!(
            matches!(&refused, Err(StoreError::Conflict { path, .. }) if *path == moved()),
            "{kind}: {refused:?}"
        );
        let kept = documents.load(&moved()).unwrap().secrets;
        assert_eq!(kept[&token()].expose(), "typed-later", "{kind}");
        assert!(documents.load(&create()).is_err(), "{kind}");
    }
}

#[test]
fn a_secret_saved_beside_a_group_that_only_got_an_order_stays_after_the_undo() {
    for (kind, _folder, documents) in both_kinds_of_documents() {
        let before = documents.load(&users()).unwrap().document;
        let mut changes = a_move(&*documents, PrivateFiles::Remove);
        changes.writes[0].secrets = SecretMap::new();
        let undo = documents.change_many(changes).unwrap();
        save_a_token(&*documents, &users());
        assert_eq!(undo.put_back(), Ok(()), "{kind}");
        let loaded = documents.load(&users()).unwrap();
        assert_eq!(loaded.document, before, "{kind}");
        assert_eq!(loaded.secrets[&token()].expose(), "typed-later", "{kind}");
        assert!(documents.load(&create()).is_ok(), "{kind}");
    }
}

#[test]
fn a_document_that_the_last_commit_has_is_found() {
    use pirap_application::ports::GitReader;
    let folder = temporary();
    new_repository(folder.path());
    fill(folder.path());
    let reader = open(folder.path()).git;
    let asked = [create(), moved()];
    assert_eq!(reader.in_the_last_commit(&asked).unwrap(), BTreeSet::new());
    git(folder.path(), &["add", "-A"]);
    git(folder.path(), &["commit", "--quiet", "-m", "all"]);
    fs::remove_file(folder.path().join("pirap").join(create().as_str())).unwrap();
    let found = reader.in_the_last_commit(&asked).unwrap();
    assert_eq!(found, BTreeSet::from([create()]));
}
