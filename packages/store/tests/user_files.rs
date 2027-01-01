mod files;

use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use pirap_application::ports::FileReaders::{AsTheUserSet, OnlyTheOwner};
use pirap_application::ports::{ExternalFileError, ExternalFiles};
use pirap_domain::SecretValue;
use pirap_domain::env_file::MAX_IMPORT_BYTES;
use pirap_store::UserFiles;

use files::{
    FullDisk, Running, StallAtWrite, git, is_in_index, mode, new_repository, open, role, root,
    snapshot, temporary, write,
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
    let read = |path: &Path| files.read_text(path, &root(folder.path()));
    write(&at(".env"), "A=ก");
    assert_eq!(read(&at(".env")).unwrap().expose(), "A=ก");
    fs::write(at("full"), vec![b'a'; MAX_IMPORT_BYTES]).unwrap();
    assert!(read(&at("full")).is_ok());
    fs::write(at("large"), vec![b'a'; MAX_IMPORT_BYTES + 1]).unwrap();
    fs::write(at("binary"), [0xff, 0xfe]).unwrap();
    let fifo = Command::new("mkfifo").arg(at("fifo")).status().unwrap();
    assert!(fifo.success());
    assert!(matches!(
        read(&at("large")),
        Err(ExternalFileError::TooLarge { .. })
    ));
    assert_eq!(
        read(&at("binary")),
        Err(ExternalFileError::NotText(at("binary")))
    );
    assert_eq!(
        read(&at("none")),
        Err(ExternalFileError::NotFound(at("none")))
    );
    for not_a_file in [folder.path().to_owned(), at("fifo")] {
        assert!(matches!(
            read(&not_a_file),
            Err(ExternalFileError::Io { .. })
        ));
    }
}

#[test]
fn a_file_of_the_workspace_is_never_read_from_outside_it() {
    let folder = temporary();
    let at = |name: &str| folder.path().join(name);
    let shop = root(&at("shop"));
    let read = |name: &str| {
        let text = UserFiles::default().read_text(&at(name), &shop);
        text.map(|text| text.expose().to_owned())
    };
    write(&at("shop/config/real.env"), "INSIDE=1");
    write(&at("other/.env"), "KEY=hunter2");
    let link = |to: &str, name: &str| symlink(to, at(name)).unwrap();
    link("../other/.env", "shop/.env");
    link(".env", "shop/again.env");
    link("../other", "shop/folder");
    link("..", "shop/up");
    link("shop", "alias");
    for name in [
        "shop/.env",
        "shop/again.env",
        "shop/folder/.env",
        "shop/folder/../other/.env",
        "shop/up/other/.env",
        "other/../shop/.env",
        "alias/.env",
    ] {
        let refused = ExternalFileError::OutsideWorkspace(at(name));
        assert_eq!(read(name), Err(refused), "{name}");
    }

    link("config/real.env", "shop/inside.env");
    link("../shop/config", "shop/around");
    link("../other/.env", "other/picked.env");
    link("other", "chosen");
    for (name, text) in [
        ("shop/config/real.env", "INSIDE=1"),
        ("shop/inside.env", "INSIDE=1"),
        ("shop/around/real.env", "INSIDE=1"),
        ("alias/inside.env", "INSIDE=1"),
        ("other/.env", "KEY=hunter2"),
        ("other/picked.env", "KEY=hunter2"),
        ("chosen/.env", "KEY=hunter2"),
        ("shop/../other/.env", "KEY=hunter2"),
    ] {
        assert_eq!(read(name).as_deref(), Ok(text), "{name}");
    }
    link("gone.env", "shop/dangling.env");
    let missing = ExternalFileError::NotFound(at("shop/dangling.env"));
    assert_eq!(read("shop/dangling.env"), Err(missing));
    let relative = UserFiles::default().read_text(Path::new("inside.env"), &shop);
    assert_eq!(relative.unwrap().expose(), "INSIDE=1");
}

#[test]
fn a_file_of_the_repository_is_never_read_from_outside_it() {
    let folder = temporary();
    let at = |name: &str| folder.path().join(name);
    let repo = at("repo");
    write(&at("repo/config/real.env"), "INSIDE=1");
    write(&at("far/.env"), "KEY=hunter2");
    fs::create_dir_all(at("repo/api/vendor")).unwrap();
    new_repository(&repo);
    for (to, name) in [
        ("../../far/.env", "repo/config/.env"),
        ("../../far", "repo/config/folder"),
        ("real.env", "repo/config/inside.env"),
        ("../config", "repo/api/shared"),
        ("../../config/real.env", "repo/api/vendor/up.env"),
        ("../../../far/.env", "repo/api/vendor/out.env"),
        ("../repo/config/.env", "far/into.env"),
        ("loop.env", "far/loop.env"),
    ] {
        symlink(to, at(name)).unwrap();
    }
    let read = |workspace: &str, name: &str| {
        let text = UserFiles::default().read_text(Path::new(name), &root(&at(workspace)));
        text.map(|text| text.expose().to_owned())
    };
    let into = at("far/into.env");
    let into = into.to_str().unwrap();
    let refused = |name: &str| Err(ExternalFileError::OutsideWorkspace(name.into()));
    for with_a_nested_worktree in [false, true] {
        if with_a_nested_worktree {
            new_repository(&at("repo/api/vendor"));
        }
        for name in [
            "../config/.env",
            "../CONFIG/.env",
            "../config/folder/.env",
            "shared/.env",
            "vendor/out.env",
            into,
        ] {
            assert_eq!(read("repo/api", name), refused(name), "{name}");
        }
        for (name, text) in [
            ("../config/real.env", "INSIDE=1"),
            ("../config/inside.env", "INSIDE=1"),
            ("shared/real.env", "INSIDE=1"),
            ("vendor/up.env", "INSIDE=1"),
            ("../../far/.env", "KEY=hunter2"),
            ("vendor/../../../far/.env", "KEY=hunter2"),
        ] {
            assert_eq!(read("repo/api", name).as_deref(), Ok(text), "{name}");
        }
        let of_vendor = read("repo/api/vendor", "up.env");
        if with_a_nested_worktree {
            assert_eq!(of_vendor, refused("up.env"));
        } else {
            assert_eq!(of_vendor.as_deref(), Ok("INSIDE=1"));
        }
    }
    assert!(read("repo/api", "../../far/loop.env").is_err());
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

#[test]
fn the_real_place_of_a_file_is_told_and_a_folder_or_nothing_is_refused() {
    let folder = temporary();
    let folder = fs::canonicalize(folder.path()).unwrap();
    let (file, link) = (folder.join("a.pem"), folder.join("b.pem"));
    write(&file, "x");
    symlink(&file, &link).unwrap();
    let files = UserFiles::default();
    assert_eq!(files.real_file(&link), Ok(file.clone()));
    assert_eq!(files.real_file(&folder.join("./a.pem")), Ok(file));
    let gone = folder.join("gone");
    let missing = Err(ExternalFileError::NotFound(gone.clone()));
    assert_eq!(files.real_file(&gone), missing);
    assert!(matches!(
        files.real_file(&folder),
        Err(ExternalFileError::Io { .. })
    ));
}

#[test]
fn bytes_that_are_not_text_are_saved_as_they_are() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("answer.bin");
    let bytes = [0, 159, 146, 150, 255, b'\r', b'\n'];
    UserFiles::default()
        .write_whole_bytes(&file, &bytes, OnlyTheOwner)
        .expect("saved");
    assert_eq!(fs::read(&file).expect("read"), bytes);
}
