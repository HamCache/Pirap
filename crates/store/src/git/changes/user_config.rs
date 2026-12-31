use std::path::{Path, PathBuf};

use gix::Repository;
use gix::bstr::{BString, ByteSlice};
use gix::config::{File, Source};

use super::place::bytes_of;

const TAKEN_FROM_THE_USER: [&str; 4] = [
    "core.excludesFile",
    "core.attributesFile",
    "core.autocrlf",
    "core.eol",
];
const NAMES_A_FILE: [(&str, &str); 2] = [
    ("core.excludesFile", "ignore"),
    ("core.attributesFile", "attributes"),
];

#[derive(Debug, Clone, Default)]
pub struct UserConfig {
    home: Option<PathBuf>,
    git_folder: Option<PathBuf>,
}

pub(super) struct Drivers {
    of_the_user: Option<File>,
}

impl UserConfig {
    pub fn of_this_user() -> Self {
        let variable = |name| std::env::var_os(name).map(PathBuf::from);
        let home = variable("HOME").filter(|home| home.is_absolute());
        let config = variable("XDG_CONFIG_HOME").filter(|folder| folder.is_absolute());
        Self {
            git_folder: config
                .or_else(|| Some(home.as_ref()?.join(".config")))
                .map(|folder| folder.join("git")),
            home,
        }
    }

    pub fn at_home(home: &Path) -> Self {
        Self {
            home: Some(home.to_owned()),
            git_folder: Some(home.join(".config/git")),
        }
    }

    pub(super) fn in_the_home(&self, inside: &str) -> Option<PathBuf> {
        self.home.as_ref().map(|home| home.join(inside))
    }

    pub(super) fn apply(&self, repository: &mut Repository) -> Drivers {
        let user = self.read(repository);
        let own = repository.config_snapshot();
        let mut values: Vec<BString> = Vec::new();
        for key in TAKEN_FROM_THE_USER {
            let value = own
                .string(key)
                .or_else(|| user.as_ref()?.string(key))
                .map(|value| self.without_a_tilde(&value))
                .or_else(|| {
                    let (_, file) = NAMES_A_FILE.iter().find(|(name, _)| *name == key)?;
                    let file = self.git_folder.as_ref()?.join(file);
                    Some(bytes_of(&file).to_owned())
                });
            if let Some(value) = value {
                values.push([key.as_bytes(), b"=", value.as_slice()].concat().into());
            }
        }
        let mut config = repository.config_snapshot_mut();
        let values = values.iter().map(|value| value.as_bstr());
        if config.append_config(values, Source::Api).is_ok() {
            let _ = config.commit();
        }
        Drivers { of_the_user: user }
    }

    fn read(&self, repository: &Repository) -> Option<File> {
        let head = repository.head_name().ok().flatten();
        let conditional = gix::config::file::includes::conditional::Context {
            git_dir: Some(repository.git_dir()),
            branch_name: head.as_ref().map(AsRef::as_ref),
        };
        let options = gix::config::file::init::Options {
            includes: gix::config::file::includes::Options {
                err_on_max_depth_exceeded: false,
                conditional,
                ..gix::config::file::includes::Options::follow_without_conditional(
                    self.home.as_deref(),
                )
            },
            lossy: true,
            ignore_io_errors: true,
        };
        let files = [
            self.git_folder.as_ref().map(|folder| folder.join("config")),
            self.home.as_ref().map(|home| home.join(".gitconfig")),
        ];
        let files = files.into_iter().flatten().map(|file| {
            gix::config::file::Metadata::from(Source::User)
                .at(file)
                .with(gix::sec::Trust::Full)
        });
        let mut buffer = Vec::new();
        File::from_paths_metadata_buf(&mut files.into_iter(), &mut buffer, false, options)
            .ok()
            .flatten()
    }

    fn without_a_tilde(&self, value: &BString) -> BString {
        let inside = value.strip_prefix(b"~/");
        match (inside, &self.home) {
            (Some(inside), Some(home)) => [bytes_of(home).as_bytes(), b"/", inside].concat().into(),
            (Some(_), None) | (None, _) => value.clone(),
        }
    }
}

impl Drivers {
    pub(super) fn clean(&self, repository: &Repository, filter: &str) -> bool {
        let own = repository.config_snapshot();
        let own = own.plumbing();
        let files = std::iter::once(own).chain(&self.of_the_user);
        let mut keys = files.flat_map(|file| ["clean", "process"].map(|key| (file, key)));
        keys.any(|(file, key)| {
            let value = file.string_by("filter", Some(filter.as_bytes().as_bstr()), key);
            value.is_some_and(|value| !value.is_empty())
        })
    }
}
