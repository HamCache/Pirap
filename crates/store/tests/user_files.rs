mod files;

use std::fs;
use std::os::unix::fs::symlink;
use std::process::Command;
use std::sync::Arc;

use pirap_application::ports::{ExternalFileError, ExternalFiles, FileReaders};
use pirap_domain::SecretValue;
use pirap_domain::env_file::MAX_IMPORT_BYTES;
use pirap_store::UserFiles;

use files::{FullDisk, mode, temporary, write};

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
            .write_whole_file(&at(name), &text, FileReaders::OnlyTheOwner)
            .unwrap();
        assert_eq!(fs::read_to_string(at(name)).unwrap(), "KEY=hidden");
        assert_eq!(mode(&at(name)), 0o600);
    }
    assert!(at("link.env").is_symlink());
    write(&at("plain.env"), "old");
    let before = mode(&at("plain.env"));
    files
        .write_whole_file(&at("plain.env"), &text, FileReaders::AsTheUserSet)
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
        files.write_whole_file(&target, &text, FileReaders::OnlyTheOwner),
        Err(ExternalFileError::DiskFull)
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), "old");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}
