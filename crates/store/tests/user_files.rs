mod files;

use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use pirap_application::ports::FileReaders::{AsTheUserSet, OnlyTheOwner};
use pirap_application::ports::{ExternalFileError, ExternalFiles};
use pirap_domain::SecretValue;
use pirap_domain::env_file::MAX_IMPORT_BYTES;
use pirap_store::UserFiles;

use files::{
    FullDisk, Running, StallAtWrite, git, is_in_index, mode, new_repository, open, role, snapshot,
    temporary, write,
};

#[test]
fn child() {
    let Some((role, folder)) = role() else {
        return;
    };
    let (_, write) = role.rsplit_once(' ').unwrap();
    let files = UserFiles::on_disk(StallAtWrite::number(write.parse().unwrap()));
    let _ = files.write_whole_file(&folder.join("dev.env"), &long_secret(), OnlyTheOwner);
}

fn long_secret() -> SecretValue {
    SecretValue::new(format!("KEY=hunter2{}", "x".repeat(10_000)))
}

#[test]
fn a_kill_inside_an_export_leaves_nothing_that_git_can_add() {
    for write in 1..=2 {
        let folder = temporary();
        new_repository(folder.path());
        drop(open(folder.path()));
        git(folder.path(), &["add", "-A"]);
        git(folder.path(), &["commit", "--quiet", "-m", "pirap"]);
        let mut export = Running::start(&format!("stall in {write}"), folder.path());
        export.wait_until_ready();
        export.kill();
        assert!(!is_in_index(folder.path(), "hunter2"), "write {write}");
        let has_secret = || {
            let files = snapshot(folder.path()).into_values();
            files
                .filter(|bytes| String::from_utf8_lossy(bytes).contains("hunter2"))
                .count()
        };
        assert_eq!(has_secret(), write - 1);
        drop(open(folder.path()));
        assert_eq!(has_secret(), 0);
    }
}

#[test]
fn a_folder_of_an_export_that_was_killed_at_its_start_is_removed_later() {
    let killed = temporary();
    let mut export = Running::start("stall in 1", killed.path());
    export.wait_until_ready();
    export.kill();
    let without_rules = temporary();
    fs::create_dir(without_rules.path().join(".pirap-export-1")).unwrap();
    let of_the_user = temporary();
    let theirs = of_the_user.path().join(".pirap-export-1");
    write(&theirs.join(".gitignore"), "");
    write(&theirs.join("contents"), "theirs");
    for (folder, is_kept) in [(killed, false), (without_rules, false), (of_the_user, true)] {
        let entry = fs::read_dir(folder.path()).unwrap().next().unwrap();
        let left = entry.unwrap().path();
        let export = |name: &str| {
            let target = folder.path().join(name);
            let text = SecretValue::new("A=1");
            UserFiles::default().write_whole_file(&target, &text, OnlyTheOwner)
        };
        export("a.env").unwrap();
        assert!(left.exists(), "another export may have just made it");
        let earlier = SystemTime::now() - Duration::from_secs(120);
        File::open(&left).unwrap().set_modified(earlier).unwrap();
        export("b.env").unwrap();
        assert_eq!(left.exists(), is_kept);
    }
}

#[test]
fn an_export_that_is_still_running_is_not_cleaned_away() {
    let folder = temporary();
    let mut export = Running::start("stall in 2", folder.path());
    export.wait_until_ready();
    let before = snapshot(folder.path()).len();
    let plain = SecretValue::new("A=1");
    UserFiles::default()
        .write_whole_file(&folder.path().join("a.env"), &plain, AsTheUserSet)
        .unwrap();
    assert_eq!(snapshot(folder.path()).len(), before + 1);
    export.kill();
    UserFiles::default()
        .write_whole_file(&folder.path().join("a.env"), &plain, AsTheUserSet)
        .unwrap();
    let left: Vec<_> = fs::read_dir(folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["a.env"]);
}

#[test]
fn cleaning_touches_only_what_an_export_made() {
    let folder = temporary();
    let outside = temporary();
    write(&outside.path().join(".gitignore"), "*\n");
    write(&outside.path().join("contents"), "theirs");
    symlink(outside.path(), folder.path().join(".pirap-export-1")).unwrap();
    write(&folder.path().join(".pirap-export-2/.gitignore"), "*.log\n");
    write(&folder.path().join(".pirap-export-2/contents"), "theirs");
    write(&folder.path().join(".pirap-export-3/.gitignore"), "*\n");
    write(&folder.path().join(".pirap-export-3/notes"), "theirs");
    write(&folder.path().join(".pirap-export-4"), "theirs");
    let before = snapshot(outside.path());
    drop(open(folder.path()));
    assert_eq!(snapshot(outside.path()), before);
    let left = snapshot(folder.path());
    for file in [
        ".pirap-export-2/contents",
        ".pirap-export-3/.gitignore",
        ".pirap-export-3/notes",
        ".pirap-export-4",
    ] {
        assert!(left.contains_key(&folder.path().join(file)), "{file}");
    }
    assert!(folder.path().join(".pirap-export-1").is_symlink());
}

#[test]
fn only_a_text_file_under_the_limit_is_read() {
    let folder = temporary();
    let at = |name: &str| folder.path().join(name);
    let files = UserFiles::default();
    write(&at(".env"), "A=ก");
    assert_eq!(files.read_text(&at(".env")).unwrap().expose(), "A=ก");
    fs::write(at("full"), vec![b'a'; MAX_IMPORT_BYTES]).unwrap();
    assert!(files.read_text(&at("full")).is_ok());
    fs::write(at("large"), vec![b'a'; MAX_IMPORT_BYTES + 1]).unwrap();
    fs::write(at("binary"), [0xff, 0xfe]).unwrap();
    let fifo = Command::new("mkfifo").arg(at("fifo")).status().unwrap();
    assert!(fifo.success());
    assert!(matches!(
        files.read_text(&at("large")),
        Err(ExternalFileError::TooLarge { .. })
    ));
    assert_eq!(
        files.read_text(&at("binary")),
        Err(ExternalFileError::NotText(at("binary")))
    );
    assert_eq!(
        files.read_text(&at("none")),
        Err(ExternalFileError::NotFound(at("none")))
    );
    for not_a_file in [folder.path().to_owned(), at("fifo")] {
        assert!(matches!(
            files.read_text(&not_a_file),
            Err(ExternalFileError::Io { .. })
        ));
    }
}

#[test]
fn an_export_with_secrets_is_only_for_the_owner() {
    let folder = temporary();
    let at = |name: &str| folder.path().join(name);
    let files = UserFiles::default();
    let text = SecretValue::new("KEY=hidden");
    write(&at("open.env"), "old");
    symlink(at("open.env"), at("link.env")).unwrap();
    for name in ["new.env", "link.env"] {
        files
            .write_whole_file(&at(name), &text, OnlyTheOwner)
            .unwrap();
        assert_eq!(fs::read_to_string(at(name)).unwrap(), "KEY=hidden");
        assert_eq!(mode(&at(name)), 0o600);
    }
    assert!(at("link.env").is_symlink());
    write(&at("plain.env"), "old");
    let before = mode(&at("plain.env"));
    files
        .write_whole_file(&at("plain.env"), &text, AsTheUserSet)
        .unwrap();
    assert_eq!(mode(&at("plain.env")), before);
}

#[test]
fn an_export_that_fails_leaves_the_old_file_and_nothing_else() {
    let folder = temporary();
    let target = folder.path().join("dev.env");
    write(&target, "old");
    let disk = Arc::new(FullDisk::default());
    disk.set_full(true);
    let files = UserFiles::on_disk(disk);
    let text = SecretValue::new("KEY=hidden");
    assert_eq!(
        files.write_whole_file(&target, &text, OnlyTheOwner),
        Err(ExternalFileError::DiskFull)
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), "old");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}
