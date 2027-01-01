mod files;

use std::fs::{self, File, Permissions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pirap_application::ports::{
    DocumentStore, LocalChanges, SaveRequest, SecretChanges, StoreError,
};
use pirap_domain::{ContentHash, LocalMap, SecretMap, SecretSlot, SecretValue, VarName};
use pirap_store::Disk;

use files::{
    dev, environment, open, open_on, save, save_with_secret, secret, snapshot, temporary, token,
    write,
};

const BY_HAND: &str = "# typed by hand\npirap: 1\nvariables:\n    - {name: base_url, value: 'a'}\n    - {secret: true, name: api_token}\n";
const SECRETS: &str =
    "# mine\npirap: 1\nsecrets: {variables/api_token: 'old', variables/other: 'x'}\n";
const LOCALS: &str = "# mine\npirap: 1\nvalues: {base_url: 'script', other: 'y'}\n";

fn name(text: &str) -> VarName {
    VarName::parse(text).expect("a valid name")
}

fn environments(folder: &Path) -> PathBuf {
    folder.join("pirap/environments")
}

fn write_by_hand(folder: &Path) -> ContentHash {
    let files = [("yaml", BY_HAND), ("secret", SECRETS), ("local", LOCALS)];
    for (ending, text) in files {
        write(&environments(folder).join(format!("dev.{ending}")), text);
    }
    ContentHash::of(BY_HAND.as_bytes())
}

fn clear(variable: &str) -> LocalChanges {
    LocalChanges {
        remove: [name(variable)].into(),
        ..LocalChanges::default()
    }
}

fn request(base: ContentHash) -> SaveRequest {
    save_with_secret("b", "new", Some(base))
}

#[derive(Debug, Default)]
struct WatchedDisk {
    fail_at: Option<usize>,
    fail_sync_at: Option<usize>,
    written: Mutex<Vec<String>>,
    synced: AtomicUsize,
}

impl Disk for WatchedDisk {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        let mut written = self.written.lock().expect("no test panics here");
        written.push(String::from_utf8_lossy(bytes).into_owned());
        if self.fail_at == Some(written.len()) {
            return Err(ErrorKind::StorageFull.into());
        }
        io::Write::write_all(file, bytes)
    }

    fn sync_folder(&self, folder: &Path) -> io::Result<()> {
        let number = self.synced.fetch_add(1, Ordering::SeqCst) + 1;
        if self.fail_sync_at == Some(number) {
            return Err(ErrorKind::StorageFull.into());
        }
        File::open(folder)?.sync_all()
    }
}

#[test]
fn an_undone_save_brings_back_every_byte() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let base = write_by_hand(folder.path());
    let before = snapshot(&environments(folder.path()));
    let saved = documents
        .save_undoable(request(base), clear("base_url"))
        .unwrap();
    let loaded = documents.load(&dev()).unwrap();
    assert_eq!(loaded.document, environment("b"));
    assert_eq!(loaded.secrets[&token()].expose(), "new");
    assert_eq!(loaded.locals, LocalMap::from([(name("other"), "y".into())]));
    assert!(!format!("{saved:?}").contains("new"));
    documents.undo(&saved).unwrap();
    assert_eq!(snapshot(&environments(folder.path())), before);
}

#[test]
fn an_undone_new_file_is_gone_with_its_secret() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let request = save_with_secret("a", "new", None);
    let saved = documents.save_undoable(request, LocalChanges::default());
    documents.undo(&saved.unwrap()).unwrap();
    assert_eq!(snapshot(&environments(folder.path())), Default::default());
}

#[test]
fn the_secret_is_written_before_the_yaml_and_the_script_value_last() {
    let folder = temporary();
    let disk = Arc::new(WatchedDisk::default());
    let documents = open_on(folder.path(), disk.clone()).documents;
    let base = write_by_hand(folder.path());
    disk.written.lock().unwrap().clear();
    let _saved = documents
        .save_undoable(request(base), clear("base_url"))
        .unwrap();
    let written = disk.written.lock().unwrap();
    let first_with = |text: &str| written.iter().position(|file| file.contains(text));
    let order = ["secrets:", "variables:\n", "values:"].map(first_with);
    assert!(order.is_sorted() && order[0].is_some(), "{order:?}");
}

#[test]
fn a_disk_that_fails_at_any_write_leaves_every_file_as_it_was() {
    let mut failures = 0;
    let cases = [(false, false), (false, true), (true, false), (true, true)];
    for (undoes, in_a_sync) in cases {
        for fail_at in 1..10 {
            let folder = temporary();
            let documents = open(folder.path()).documents;
            let base = write_by_hand(folder.path());
            let saved = undoes.then(|| {
                let saved = documents.save_undoable(request(base), clear("base_url"));
                saved.unwrap()
            });
            let before = snapshot(&environments(folder.path()));
            let disk = Arc::new(WatchedDisk {
                fail_at: (!in_a_sync).then_some(fail_at),
                fail_sync_at: in_a_sync.then_some(fail_at),
                ..WatchedDisk::default()
            });
            let documents = open_on(folder.path(), disk.clone()).documents;
            let done = match &saved {
                Some(saved) => documents.undo(saved),
                None => documents
                    .save_undoable(request(base), clear("base_url"))
                    .map(|_| ()),
            };
            if done.is_err() {
                failures += 1;
                assert_eq!(done, Err(StoreError::DiskFull));
                let after = snapshot(&environments(folder.path()));
                assert_eq!(after, before, "{undoes} {in_a_sync} {fail_at}");
            }
        }
    }
    assert!(failures >= 12, "each of the three files failed: {failures}");
}

#[test]
fn a_read_only_file_is_refused_before_anything_is_written() {
    for ending in ["yaml", "secret", "local"] {
        let folder = temporary();
        let documents = open(folder.path()).documents;
        let base = write_by_hand(folder.path());
        let before = snapshot(&environments(folder.path()));
        let file = environments(folder.path()).join(format!("dev.{ending}"));
        let set_mode = |mode| fs::set_permissions(&file, Permissions::from_mode(mode)).unwrap();
        set_mode(0o400);
        let save = || documents.save_undoable(request(base), clear("base_url"));
        let is_refused = |result: Result<(), StoreError>| {
            assert!(
                matches!(&result, Err(StoreError::Permission(path)) if path.ends_with(format!("dev.{ending}"))),
                "{result:?}"
            );
        };
        is_refused(save().map(|_| ()));
        assert_eq!(snapshot(&environments(folder.path())), before);
        set_mode(0o600);
        let saved = save().unwrap();
        let after = snapshot(&environments(folder.path()));
        set_mode(0o400);
        is_refused(documents.undo(&saved));
        assert_eq!(snapshot(&environments(folder.path())), after);
    }
}

#[test]
fn an_undo_keeps_what_others_put_in_the_private_files() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let base = write_by_hand(folder.path());
    let saved = documents
        .save_undoable(request(base), clear("base_url"))
        .unwrap();
    let theirs = SecretSlot::parse("variables/theirs").unwrap();
    let secrets = SecretChanges {
        set: SecretMap::from([(theirs.clone(), SecretValue::new("t"))]),
        ..SecretChanges::default()
    };
    documents.change_secrets(&dev(), secrets).unwrap();
    let locals = LocalChanges {
        set: LocalMap::from([(name("theirs"), "l".into())]),
        ..LocalChanges::default()
    };
    documents.change_locals(&dev(), locals).unwrap();
    documents.undo(&saved).unwrap();
    let loaded = documents.load(&dev()).unwrap();
    assert_eq!(loaded.hash, base);
    assert_eq!(loaded.secrets[&token()].expose(), "old");
    assert_eq!(loaded.secrets[&theirs].expose(), "t");
    assert_eq!(loaded.secrets.len(), 3);
    assert_eq!(loaded.locals[&name("base_url")].text(), "script");
    assert_eq!(loaded.locals[&name("theirs")].text(), "l");
}

#[test]
fn an_undo_leaves_a_private_file_alone_that_the_save_did_not_change() {
    let newer = "pirap: 99\nsecrets: {}\nvalues: {}\nmore: 1\n";
    let by_hand = [
        (
            "secret",
            "# edited since\npirap: 1\nsecrets: {variables/other: 'z'}\nnote: 1\n",
        ),
        (
            "local",
            "# edited since\npirap: 1\nvalues: {other: 'z'}\nnote: 1\n",
        ),
        ("secret", newer),
        ("local", newer),
    ];
    for (ending, text) in by_hand {
        let folder = temporary();
        let documents = open(folder.path()).documents;
        let base = write_by_hand(folder.path());
        let mut expected = snapshot(&environments(folder.path()));
        let saved = documents
            .save_undoable(save("b", Some(base)), LocalChanges::default())
            .unwrap();
        let file = environments(folder.path()).join(format!("dev.{ending}"));
        write(&file, text);
        fs::set_permissions(&file, Permissions::from_mode(0o400)).unwrap();
        expected.insert(file, text.as_bytes().to_vec());
        documents.undo(&saved).unwrap();
        assert_eq!(snapshot(&environments(folder.path())), expected);
    }
}

#[test]
fn an_undo_never_overwrites_a_newer_value() {
    type Change = fn(&dyn DocumentStore, ContentHash);
    let changes: [Change; 3] = [
        |documents, hash| {
            documents.save(save("theirs", Some(hash))).unwrap();
        },
        |documents, _| {
            let changes = SecretChanges {
                set: secret("theirs"),
                ..SecretChanges::default()
            };
            documents.change_secrets(&dev(), changes).unwrap();
        },
        |documents, _| {
            let changes = LocalChanges {
                set: LocalMap::from([(name("base_url"), "theirs".into())]),
                ..LocalChanges::default()
            };
            documents.change_locals(&dev(), changes).unwrap();
        },
    ];
    for change in changes {
        let folder = temporary();
        let documents = open(folder.path()).documents;
        let base = write_by_hand(folder.path());
        let saved = documents
            .save_undoable(request(base), clear("base_url"))
            .unwrap();
        change(&documents, documents.load(&dev()).unwrap().hash);
        let after = snapshot(&environments(folder.path()));
        let undone = documents.undo(&saved);
        assert!(matches!(undone, Err(StoreError::Conflict { .. })));
        assert_eq!(snapshot(&environments(folder.path())), after);
    }
}

#[derive(Debug)]
struct EditsBeforeTheRename {
    file: PathBuf,
    writes_left: AtomicUsize,
}

impl Disk for EditsBeforeTheRename {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        if self.writes_left.fetch_sub(1, Ordering::SeqCst) == 1 {
            fs::write(&self.file, "pirap: 1\nvariables: []\n")?;
        }
        io::Write::write_all(file, bytes)
    }
}

#[test]
fn an_edit_from_outside_is_not_overwritten_during_a_save_or_an_undo() {
    for undoes in [false, true] {
        let folder = temporary();
        let documents = open(folder.path()).documents;
        let base = write_by_hand(folder.path());
        let save = |documents: &dyn DocumentStore| {
            documents.save_undoable(request(base), clear("base_url"))
        };
        let saved = undoes.then(|| save(&documents).unwrap());
        let before = documents.load(&dev()).unwrap();
        let file = environments(folder.path()).join("dev.yaml");
        let disk = EditsBeforeTheRename {
            file: file.clone(),
            writes_left: AtomicUsize::new(if undoes { 1 } else { 2 }),
        };
        let documents = open_on(folder.path(), Arc::new(disk)).documents;
        let done = match &saved {
            Some(saved) => documents.undo(saved),
            None => save(&documents).map(|_| ()),
        };
        assert!(matches!(done, Err(StoreError::Conflict { .. })), "{done:?}");
        let text = fs::read_to_string(file).unwrap();
        assert_eq!(text, "pirap: 1\nvariables: []\n");
        let after = documents.load(&dev()).unwrap();
        assert_eq!(
            (after.secrets, after.locals),
            (before.secrets, before.locals)
        );
    }
}
