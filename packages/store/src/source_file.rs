use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

use crate::git;
use crate::regular_file::Links;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SourceFile {
    At { path: PathBuf, links: Links },
    LeadsOutside,
}

#[derive(Debug)]
pub(crate) struct SourceRoot {
    workspace: PathBuf,
    boundary: PathBuf,
}

impl SourceRoot {
    pub(crate) fn of(workspace: &Path) -> io::Result<Self> {
        Self::for_a_user(workspace, std::env::home_dir().as_deref())
    }

    fn for_a_user(workspace: &Path, home: Option<&Path>) -> io::Result<Self> {
        let workspace = workspace.canonicalize()?;
        let home = home.and_then(|home| home.canonicalize().ok());
        let holds_the_home = |folder: &Path| {
            let home = home.as_deref();
            home.is_some_and(|home| home.starts_with(folder))
        };
        let around = git::worktree_around(&workspace);
        let boundary = around.filter(|worktree| !holds_the_home(worktree));
        Ok(Self {
            boundary: boundary.unwrap_or(&workspace).to_owned(),
            workspace,
        })
    }

    pub(crate) fn find(&self, file: &Path) -> io::Result<SourceFile> {
        let file = self.workspace.join(file);
        let target = file.canonicalize()?;
        Ok(if self.holds(&target) {
            SourceFile::At {
                path: target,
                links: Links::Refuse,
            }
        } else if self.has_a_link_on_the_way_to(&file) {
            SourceFile::LeadsOutside
        } else {
            SourceFile::At {
                path: file,
                links: Links::Follow,
            }
        })
    }

    pub(crate) fn holds(&self, real: &Path) -> bool {
        real.starts_with(&self.boundary)
    }

    fn has_a_link_on_the_way_to(&self, file: &Path) -> bool {
        const MOST_LINKS_OF_A_PATH: usize = 32;

        let mut folder = PathBuf::new();
        let mut left = parts_from_the_end(file);
        let mut links = 0;
        while let Some(part) = left.pop() {
            let path = folder.join(&part);
            let Ok(target) = fs::read_link(&path) else {
                folder = path;
                continue;
            };
            links += 1;
            let is_ours = folder.canonicalize().is_ok_and(|real| self.holds(&real));
            if is_ours || links > MOST_LINKS_OF_A_PATH {
                return true;
            }
            left.extend(parts_from_the_end(&target));
        }
        false
    }
}

fn parts_from_the_end(path: &Path) -> Vec<PathBuf> {
    let parts = path.components().map(Component::as_os_str);
    parts
        .rev()
        .map(OsStr::to_owned)
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::regular_file::{is_a_link, open_to_read};

    #[test]
    fn a_home_that_is_a_worktree_does_not_widen_the_limit() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().join("home");
        let shop = home.join("downloads/shop");
        fs::create_dir_all(&shop).unwrap();
        fs::write(home.join("credentials"), "hunter2").unwrap();
        symlink("../../credentials", shop.join(".env")).unwrap();
        let find = |home: Option<&Path>| {
            let root = SourceRoot::for_a_user(&shop, home).unwrap();
            root.find(Path::new(".env")).unwrap()
        };
        for worktree in [&home, folder.path()] {
            fs::create_dir(worktree.join(".git")).unwrap();
            assert_eq!(find(Some(&home)), SourceFile::LeadsOutside);
            assert!(matches!(find(None), SourceFile::At { .. }));
            fs::remove_dir(worktree.join(".git")).unwrap();
        }
        fs::create_dir(home.join("downloads/.git")).unwrap();
        fs::write(home.join("downloads/credentials"), "ours").unwrap();
        fs::remove_file(shop.join(".env")).unwrap();
        symlink("../credentials", shop.join(".env")).unwrap();
        assert!(matches!(find(Some(&home)), SourceFile::At { .. }));
    }

    #[test]
    fn a_link_made_after_the_check_is_not_followed() {
        let folder = tempfile::tempdir().unwrap();
        let shop = folder.path().join("shop");
        fs::create_dir(&shop).unwrap();
        fs::write(folder.path().join("secret"), "hunter2").unwrap();
        fs::write(shop.join("real.env"), "A=1").unwrap();
        symlink("real.env", shop.join(".env")).unwrap();
        let found = SourceRoot::of(&shop)
            .and_then(|root| root.find(Path::new(".env")))
            .unwrap();
        let SourceFile::At { path, links } = found else {
            panic!("the file is in the workspace");
        };
        assert!(open_to_read(&path, links).is_ok());
        fs::remove_file(shop.join("real.env")).unwrap();
        symlink("../secret", shop.join("real.env")).unwrap();
        assert!(is_a_link(&open_to_read(&path, links).unwrap_err()));
    }
}
