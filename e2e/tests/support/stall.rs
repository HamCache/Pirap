use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pirap_application::App;
use pirap_store::{Disk, FileOptions, FolderWorkspaces};

use super::{start_with, this_test_in_a_child, wait_until};

const STALLED: &str = "stalled";
const ENDED: &str = "ended";
const STALL_AT: &str = "PIRAP_E2E_STALL_AT";

#[derive(Debug)]
pub struct StallingDisk {
    folder: PathBuf,
    writes_left: Mutex<Option<usize>>,
}

impl Disk for StallingDisk {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        let mut left = self.writes_left.lock().expect("one thread writes");
        match *left {
            Some(0) => {
                file.write_all(bytes)?;
                fs::write(self.folder.join(STALLED), "")?;
                loop {
                    std::thread::park();
                }
            }
            Some(more) => *left = Some(more - 1),
            None => {}
        }
        file.write_all(bytes)
    }
}

impl StallingDisk {
    pub fn start(folder: &Path) -> (App, Arc<Self>) {
        let disk = Arc::new(Self {
            folder: folder.to_owned(),
            writes_left: Mutex::default(),
        });
        let workspaces = FolderWorkspaces::new(FileOptions {
            disk: disk.clone(),
            ..FileOptions::default()
        });
        (start_with(&folder.join("app"), workspaces), disk)
    }

    pub fn stall_in(&self, steps: impl FnOnce()) {
        let stall_at = std::env::var(STALL_AT).expect("the parent sets it");
        *self.writes_left.lock().expect("one thread writes") = stall_at.parse().ok();
        steps();
        fs::write(self.folder.join(ENDED), "").expect("the folder is writable");
    }
}

pub fn kill_at_write(number: usize, test: &str, folder: &Path) -> bool {
    let mut child = this_test_in_a_child(test, folder)
        .env(STALL_AT, number.to_string())
        .spawn()
        .expect("the test program starts again");
    wait_until("a stall or the end", Duration::from_secs(20), || {
        folder.join(STALLED).exists() || folder.join(ENDED).exists()
    });
    child.kill().expect("the child is still ours");
    child.wait().expect("the child ends");
    !folder.join(ENDED).exists()
}
