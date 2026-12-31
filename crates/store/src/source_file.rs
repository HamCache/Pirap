use std::io;
use std::path::{Component, Path, PathBuf};

use crate::regular_file::Links;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SourceFile {
    At { path: PathBuf, links: Links },
    LeadsOutside,
}

impl SourceFile {
    pub(crate) fn find(file: &Path, workspace: &Path) -> io::Result<Self> {
        let file = workspace.join(file);
        let workspace = workspace.canonicalize()?;
        let target = file.canonicalize()?;
        Ok(if !goes_into(&file, &workspace) {
            Self::At {
                path: file,
                links: Links::Follow,
            }
        } else if target.starts_with(&workspace) {
            Self::At {
                path: target,
                links: Links::Refuse,
            }
        } else {
            Self::LeadsOutside
        })
    }
}

fn goes_into(file: &Path, workspace: &Path) -> bool {
    let mut folder = PathBuf::new();
    for part in file.components() {
        let is_name = matches!(part, Component::Normal(_));
        if is_name && is_inside(&folder, workspace) {
            return true;
        }
        folder.push(part);
    }
    false
}

fn is_inside(folder: &Path, workspace: &Path) -> bool {
    folder
        .canonicalize()
        .is_ok_and(|real| real.starts_with(workspace))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::regular_file::{is_a_link, open_to_read};

    #[test]
    fn a_link_made_after_the_check_is_not_followed() {
        let folder = tempfile::tempdir().unwrap();
        let shop = folder.path().join("shop");
        fs::create_dir(&shop).unwrap();
        fs::write(folder.path().join("secret"), "hunter2").unwrap();
        fs::write(shop.join("real.env"), "A=1").unwrap();
        symlink("real.env", shop.join(".env")).unwrap();
        let found = SourceFile::find(Path::new(".env"), &shop).unwrap();
        let SourceFile::At { path, links } = found else {
            panic!("the file is in the workspace");
        };
        assert!(open_to_read(&path, links).is_ok());
        fs::remove_file(shop.join("real.env")).unwrap();
        symlink("../secret", shop.join("real.env")).unwrap();
        assert!(is_a_link(&open_to_read(&path, links).unwrap_err()));
    }
}
