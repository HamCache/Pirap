use std::collections::HashSet;
use std::env;
use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use pirap_application::ports::{ChangesError, StopSwitch};
use pirap_domain::RawText;

use super::run::{POLL, Ran, run};
use super::user_config::UserConfig;

const LONGEST_START_OF_A_SHELL: Duration = Duration::from_secs(10);
const MARK: &str = "pirap-environment-7c1d";
const TAKEN_FROM_THE_SHELL: [&str; 3] = ["PATH", "SSH_AUTH_SOCK", "GNUPGHOME"];
const KEPT_OF_GIT: [&[u8]; 3] = [b"GIT_AUTHOR_", b"GIT_COMMITTER_", b"GIT_CONFIG_"];
const USUAL_FOLDERS: [&str; 6] = [
    "/opt/homebrew/bin",
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
    "/usr/sbin",
    "/sbin",
];
const FOLDERS_AT_HOME: [&str; 2] = [".cargo/bin", ".local/bin"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchPath {
    LoginShell(PathBuf),
    Fixed(OsString),
}

#[derive(Debug, Clone)]
pub struct GitSurroundings {
    pub user: UserConfig,
    pub search_path: SearchPath,
    pub variables: Vec<(OsString, OsString)>,
    pub git_of_apple: PathBuf,
    pub developer_tools: PathBuf,
    pub time_between_looks: Duration,
}

#[derive(Debug, Default)]
pub struct GitProgram {
    around: GitSurroundings,
    from_the_shell: OnceLock<Vec<(OsString, OsString)>>,
}

struct Ready<'a> {
    taken: &'a [(OsString, OsString)],
    path: OsString,
    program: PathBuf,
}

impl Default for GitSurroundings {
    fn default() -> Self {
        let shell = env::var_os("SHELL").map(PathBuf::from);
        let is_in_a_terminal = env::var_os("TERM").is_some();
        let own_path = env::var_os("PATH").unwrap_or_default();
        Self {
            user: UserConfig::of_this_user(),
            search_path: match shell.filter(|shell| shell.is_absolute() && !is_in_a_terminal) {
                Some(shell) => SearchPath::LoginShell(shell),
                None => SearchPath::Fixed(own_path),
            },
            variables: Vec::new(),
            git_of_apple: PathBuf::from("/usr/bin/git"),
            developer_tools: PathBuf::from("/usr/bin/xcode-select"),
            time_between_looks: POLL,
        }
    }
}

impl GitProgram {
    pub fn new(around: GitSurroundings) -> Self {
        Self {
            around,
            from_the_shell: OnceLock::new(),
        }
    }

    pub(super) fn user(&self) -> &UserConfig {
        &self.around.user
    }

    fn ready(&self, stop: &StopSwitch) -> Result<Ready<'_>, ChangesError<RawText>> {
        let taken = match self.from_the_shell.get() {
            Some(taken) => taken,
            None => {
                let asked = self.ask_the_shell(stop);
                if stop.is_stopped() {
                    return Err(ChangesError::Stopped);
                }
                self.from_the_shell.get_or_init(|| asked)
            }
        };
        let path = self.path(taken);
        let program = self.find(&path).ok_or(ChangesError::GitMissing)?;
        Ok(Ready {
            taken,
            path,
            program,
        })
    }

    pub(super) fn run(
        &self,
        folder: &Path,
        arguments: &[&str],
        variables: &[(&str, &OsStr)],
        input: Vec<u8>,
        stop: &StopSwitch,
        meanwhile: &mut dyn FnMut(),
    ) -> Result<Ran, ChangesError<RawText>> {
        let Ready {
            taken,
            path,
            program,
        } = self.ready(stop)?;
        let mut command = Command::new(program);
        for (name, _) in env::vars_os() {
            let name_bytes = name.as_bytes();
            let is_kept = KEPT_OF_GIT
                .iter()
                .any(|start| name_bytes.starts_with(start));
            if name_bytes.starts_with(b"GIT_") && !is_kept {
                command.env_remove(name);
            }
        }
        command
            .current_dir(folder)
            .args(arguments)
            .envs(taken.iter().map(|(name, value)| (name, value)))
            .env("PATH", path)
            .env_remove("LC_ALL")
            .env_remove("LANGUAGE")
            .env("LC_MESSAGES", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "true")
            .env("GIT_EDITOR", "true")
            .env("GIT_SEQUENCE_EDITOR", "true")
            .env("GIT_PAGER", "cat")
            .envs(
                self.around
                    .variables
                    .iter()
                    .map(|(name, value)| (name, value)),
            )
            .envs(variables.iter().copied());
        if env::var_os("LC_ALL").is_some() || env::var_os("LANG").is_none() {
            let language = env::var_os("LC_ALL").unwrap_or_else(|| "en_US.UTF-8".into());
            command.env("LC_CTYPE", language);
        }
        let every = self.around.time_between_looks;
        run(&mut command, input, stop, None, every, meanwhile).map_err(|error| match error.kind() {
            ErrorKind::NotFound | ErrorKind::PermissionDenied => ChangesError::GitMissing,
            _ => ChangesError::Failed {
                output: RawText::new(error.to_string()),
            },
        })
    }

    fn find(&self, path: &OsStr) -> Option<PathBuf> {
        env::split_paths(path)
            .filter(|folder| folder.is_absolute())
            .map(|folder| folder.join("git"))
            .find(|git| {
                is_a_program(git) && (*git != self.around.git_of_apple || self.has_apple_git())
            })
    }

    fn has_apple_git(&self) -> bool {
        let printed = Command::new(&self.around.developer_tools)
            .arg("-p")
            .output();
        printed.is_ok_and(|printed| {
            let folder = Path::new(OsStr::from_bytes(printed.stdout.trim_ascii()));
            printed.status.success()
                && folder.is_absolute()
                && is_a_program(&folder.join("usr/bin/git"))
        })
    }

    fn path(&self, taken: &[(OsString, OsString)]) -> OsString {
        let of_the_shell = taken.iter().find(|(name, _)| name == "PATH");
        let first = match (&self.around.search_path, of_the_shell) {
            (SearchPath::Fixed(path), _) => return path.clone(),
            (SearchPath::LoginShell(_), Some((_, path))) => path.clone(),
            (SearchPath::LoginShell(_), None) => env::var_os("PATH").unwrap_or_default(),
        };
        let own = env::var_os("PATH").unwrap_or_default();
        let at_home = FOLDERS_AT_HOME.iter();
        let at_home = at_home.filter_map(|folder| self.around.user.in_the_home(folder));
        let mut known = HashSet::new();
        let folders = env::split_paths(&first)
            .chain(env::split_paths(&own))
            .chain(at_home)
            .chain(USUAL_FOLDERS.iter().map(PathBuf::from))
            .filter(|folder| folder.is_absolute() && known.insert(folder.clone()));
        env::join_paths(folders).unwrap_or(first)
    }

    fn ask_the_shell(&self, stop: &StopSwitch) -> Vec<(OsString, OsString)> {
        let SearchPath::LoginShell(shell) = &self.around.search_path else {
            return Vec::new();
        };
        let print = format!("printf {MARK}; /usr/bin/env -0; printf {MARK}");
        let mut command = Command::new(shell);
        command
            .args(["-i", "-l", "-c", &print])
            .env("PIRAP_READS_THE_ENVIRONMENT", "1");
        if let Some(home) = self.around.user.in_the_home("") {
            command.current_dir(home);
        }
        let ran = run(
            &mut command,
            Vec::new(),
            stop,
            Some(LONGEST_START_OF_A_SHELL),
            POLL,
            &mut || {},
        );
        ran.map_or_else(|_| Vec::new(), |ran| taken_from(ran.bytes()))
    }
}

fn taken_from(printed: &[u8]) -> Vec<(OsString, OsString)> {
    let mark = MARK.as_bytes();
    let position = |text: &[u8]| text.windows(mark.len()).position(|part| part == mark);
    let Some(start) = position(printed) else {
        return Vec::new();
    };
    let listed = &printed[start + mark.len()..];
    let listed = position(listed).map_or(listed, |end| &listed[..end]);
    listed
        .split(|byte| *byte == 0)
        .filter_map(|line| {
            let equals = line.iter().position(|byte| *byte == b'=')?;
            let name = std::str::from_utf8(&line[..equals]).ok()?;
            let value = OsStr::from_bytes(&line[equals + 1..]);
            let is_taken = TAKEN_FROM_THE_SHELL.contains(&name) && !value.is_empty();
            is_taken.then(|| (name.into(), value.into()))
        })
        .collect()
}

fn is_a_program(file: &Path) -> bool {
    file.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_few_variables_are_taken_from_what_a_shell_prints() {
        let printed = format!("welcome\n{MARK}PATH=/a:/b\0SECRET=x\0GNUPGHOME=\0{MARK}bye");
        assert_eq!(
            taken_from(printed.as_bytes()),
            [("PATH".into(), "/a:/b".into())]
        );
        assert_eq!(taken_from(b"PATH=/a"), []);
    }
}
