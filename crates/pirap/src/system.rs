use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use pirap_application::ports::{Clock, EditorError, EditorOpener};
use pirap_domain::{Timestamp, WorkspaceRoot};

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp::from_millis(i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
    }
}

pub struct VsCode {
    open: PathBuf,
}

impl VsCode {
    const BUNDLE: &str = "com.microsoft.VSCode";

    pub fn opened_by(open: impl Into<PathBuf>) -> Self {
        Self { open: open.into() }
    }
}

impl Default for VsCode {
    fn default() -> Self {
        Self::opened_by("/usr/bin/open")
    }
}

impl EditorOpener for VsCode {
    fn open_folder(&self, root: &WorkspaceRoot) -> Result<(), EditorError> {
        if !root.as_path().is_dir() {
            return Err(EditorError::DidNotStart(ErrorKind::NotFound));
        }
        let status = Command::new(&self.open)
            .args(["-b", Self::BUNDLE])
            .arg(root.as_path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|error| EditorError::DidNotStart(error.kind()))?;
        if status.success() {
            Ok(())
        } else {
            Err(EditorError::NotInstalled)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("pirap-{}-{name}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn program(&self, body: &str) -> PathBuf {
            let path = self.0.join("fake-open");
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_folder_is_one_argument_whatever_its_name() {
        let folder = Folder::new("arguments");
        let program = folder.program(r#"printf '%s\n' "$#" "$@" > "$(dirname "$0")/seen""#);
        for name in ["axum shop", "ร้านค้า", "-dash", "a;b $(c) 'd'"] {
            let shop = folder.0.join(name);
            fs::create_dir_all(&shop).unwrap();
            let root = WorkspaceRoot::new(&shop).unwrap();
            assert_eq!(VsCode::opened_by(&program).open_folder(&root), Ok(()));
            let seen = fs::read_to_string(folder.0.join("seen")).unwrap();
            let lines: Vec<&str> = seen.lines().collect();
            assert_eq!(lines, ["3", "-b", VsCode::BUNDLE, shop.to_str().unwrap()]);
        }
    }

    #[test]
    fn a_missing_editor_is_told_apart_from_a_failed_start() {
        let folder = Folder::new("missing");
        let root = WorkspaceRoot::new(&folder.0).unwrap();
        let absent = VsCode::opened_by(folder.program("exit 1"));
        assert_eq!(absent.open_folder(&root), Err(EditorError::NotInstalled));
        let broken = VsCode::opened_by(folder.0.join("nothing-here"));
        let not_found = Err(EditorError::DidNotStart(ErrorKind::NotFound));
        assert_eq!(broken.open_folder(&root), not_found);
        let gone = WorkspaceRoot::new(folder.0.join("gone")).unwrap();
        assert_eq!(absent.open_folder(&gone), not_found);
    }
}
