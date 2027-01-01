use gpui_kit::{App, SharedString};
use pirap_application::ports::{ChangesError, PrivateFile, SwitchRefusal};
use pirap_application::session::{ChangedByHook, FindingPlace, SecretsInCommit};
use pirap_domain::{BranchName, DocKind, DocPath, Operation, WorkspacePath};
use pirap_text::{Msg, digits};

use crate::screens::environment::desk::place_name;
use crate::screens::git::model::{
    CommitTrouble, FilePath, GitProblem, LooksSecret, SecretPlace, Unfinished,
};
use crate::screens::{line_of_the_message, place_line};
use crate::shared::{as_written, home_path};

const FILES_SHOWN: usize = 5;

fn problem(title: Msg, about: Msg) -> GitProblem {
    GitProblem::new(title, about)
}

fn lines<T: ToString>(items: impl Iterator<Item = T>) -> SharedString {
    let lines: Vec<String> = items.map(|item| item.to_string()).collect();
    if lines.len() > 1 {
        lines.join("\n").into()
    } else {
        SharedString::default()
    }
}

fn name_of(path: &WorkspacePath) -> String {
    as_written(&path.name()).to_string()
}

pub(crate) fn unfinished(operation: Operation) -> Unfinished {
    match operation {
        Operation::Merge => Unfinished::Merge,
        Operation::Rebase => Unfinished::Rebase,
        Operation::CherryPick => Unfinished::CherryPick,
        Operation::Revert => Unfinished::Revert,
        Operation::Bisect => Unfinished::Bisect,
    }
}

fn unfinished_title(operation: Operation) -> Msg {
    match operation {
        Operation::Merge => Msg::GitMerging,
        Operation::Rebase => Msg::GitRebasing,
        Operation::CherryPick => Msg::GitCherryPicking,
        Operation::Revert => Msg::GitReverting,
        Operation::Bisect => Msg::GitBisecting,
    }
}

pub(crate) fn busy() -> CommitTrouble {
    CommitTrouble::Problems(vec![problem(Msg::GitBusy, Msg::GitBusyAbout)])
}

fn command_to_leave_git(path: &WorkspacePath) -> String {
    let path = path.to_string();
    let is_plain = path
        .chars()
        .all(|letter| letter.is_alphanumeric() || "/._-".contains(letter));
    if is_plain {
        format!("git rm --cached {path}")
    } else {
        let quoted = path.replace('\'', r"'\''");
        format!("git rm --cached '{}'", as_written(&quoted))
    }
}

fn private(files: &[PrivateFile]) -> Option<GitProblem> {
    let tracked = files.iter().find(|file| file.is_in_last_commit);
    let file = tracked.or_else(|| files.first())?;
    let about = match tracked {
        Some(file) => Msg::GitPrivateTrackedAbout {
            command: command_to_leave_git(&file.path),
        },
        None => Msg::GitPrivateStagedAbout,
    };
    let title = Msg::GitPrivateStaged {
        file: name_of(&file.path),
        count: digits(files.len() as u64),
    };
    Some(GitProblem {
        output: lines(files.iter().map(|file| &file.path)),
        ..problem(title, about)
    })
}

fn index_behind() -> GitProblem {
    problem(Msg::GitIndexBehind, Msg::GitIndexBehindAbout)
}

pub(crate) fn of_git(error: ChangesError) -> CommitTrouble {
    let told = |title, about, output: String| GitProblem {
        output: output.into(),
        ..problem(title, about)
    };
    let problem = match error {
        ChangesError::HookRefused { hook, output } => {
            return CommitTrouble::Hook {
                name: hook.into(),
                output: output.as_str().to_owned().into(),
            };
        }
        ChangesError::Git(_) => problem(Msg::BranchUnreadable, Msg::GitUnreadableAbout),
        ChangesError::NoRepository => problem(Msg::GitNoRepository, Msg::GitNoRepositoryAbout),
        ChangesError::GitIsThere(git) => {
            let path = home_path(&git).to_string();
            problem(Msg::GitGitIsThere { path }, Msg::GitInitFailedAbout)
        }
        ChangesError::DraftsUnwritten => {
            problem(Msg::BranchDraftsUnwritten, Msg::BranchDraftsUnwrittenAbout)
        }
        ChangesError::InitLeftGit { git, output } => {
            let path = home_path(&git).to_string();
            told(
                Msg::GitInitFailed,
                Msg::GitInitLeft { path },
                output.as_str().to_owned(),
            )
        }
        ChangesError::GitMissing => problem(Msg::GitGitMissing, Msg::GitGitMissingAbout),
        ChangesError::IndexLocked => problem(Msg::GitLocked, Msg::GitLockedAbout),
        ChangesError::Busy => problem(Msg::GitBusy, Msg::GitBusyAbout),
        ChangesError::Stopped | ChangesError::HookStoppedAfterSwitch => {
            problem(Msg::GitStopped, Msg::GitStoppedAbout)
        }
        ChangesError::PrivateFiles(files) => match private(&files) {
            Some(problem) => problem,
            None => problem(Msg::GitFailed, Msg::GitPrivateStagedAbout),
        },
        ChangesError::Conflicted(files) => {
            let file = files.first().map(name_of).unwrap_or_default();
            GitProblem {
                output: lines(files.iter()),
                ..problem(Msg::GitConflict { file }, Msg::GitConflictAbout)
            }
        }
        ChangesError::NothingStaged => problem(Msg::GitNothingStaged, Msg::GitNothingStagedAbout),
        ChangesError::EmptyMessage => problem(Msg::GitMessageMissing, Msg::GitHookAbout),
        ChangesError::OperationInProgress(operation) => {
            problem(unfinished_title(operation), Msg::GitUnfinishedAbout)
        }
        ChangesError::HeadMoved {
            commit,
            index_is_behind,
        } => {
            return CommitTrouble::HeadMoved {
                commit: commit.short().to_owned().into(),
                index: index_is_behind.then(|| Box::new(index_behind())),
            };
        }
        ChangesError::IndexMoved => problem(Msg::GitIndexMoved, Msg::GitIndexMovedAbout),
        ChangesError::SecretsUnread(_) => {
            problem(Msg::GitSecretsUnread, Msg::GitSecretsUnreadAbout)
        }
        ChangesError::NoIdentity => problem(Msg::GitNoIdentity, Msg::GitNoIdentityAbout),
        ChangesError::SigningFailed { output } => told(
            Msg::GitSigning,
            Msg::GitSigningAbout,
            output.as_str().to_owned(),
        ),
        ChangesError::Failed { output }
        | ChangesError::SwitchRefused { output, .. }
        | ChangesError::HookFailedAfterSwitch { output } => told(
            Msg::GitFailed,
            Msg::GitFailedAbout,
            output.as_str().to_owned(),
        ),
    };
    CommitTrouble::Problems(vec![problem])
}

fn single(error: ChangesError) -> GitProblem {
    match of_git(error) {
        CommitTrouble::Problems(mut problems) if !problems.is_empty() => problems.remove(0),
        _ => problem(Msg::GitFailed, Msg::GitFailedAbout),
    }
}

pub(crate) fn of_an_init(error: ChangesError) -> CommitTrouble {
    let output = match &error {
        ChangesError::Failed { output } => output.as_str().to_owned(),
        ChangesError::Stopped => String::new(),
        ChangesError::DraftsUnwritten => {
            let about = Msg::BranchDraftsUnwrittenAbout;
            return CommitTrouble::Problems(vec![problem(Msg::GitInitDraftsUnwritten, about)]);
        }
        _ => return CommitTrouble::Problems(vec![single(error)]),
    };
    CommitTrouble::Problems(vec![GitProblem {
        output: output.into(),
        ..problem(Msg::GitInitFailed, Msg::GitInitFailedAbout)
    }])
}

fn first_files(files: &[String], cx: &App) -> SharedString {
    let mut shown: Vec<String> = files.iter().take(FILES_SHOWN).cloned().collect();
    let rest = files.len() - shown.len();
    if rest > 0 {
        let count = digits(rest as u64);
        shown.push(Msg::BranchMoreFiles { count }.text(cx).to_string());
    }
    shown.join("\n").into()
}

fn of_a_refusal(branch: String, why: &SwitchRefusal, cx: &App) -> GitProblem {
    match why {
        SwitchRefusal::NotCommitted(files) => {
            let count = digits(files.len() as u64);
            GitProblem {
                output: first_files(files, cx),
                ..problem(
                    Msg::BranchSwitchWouldOverwrite,
                    Msg::BranchSwitchWouldOverwriteAbout { count },
                )
            }
        }
        SwitchRefusal::InTheWay(files) => GitProblem {
            output: first_files(files, cx),
            ..problem(
                Msg::BranchSwitchInTheWay,
                Msg::BranchSwitchInTheWayAbout { branch },
            )
        },
        SwitchRefusal::Unfinished(operation) => problem(
            unfinished_title(*operation),
            Msg::BranchSwitchUnfinishedAbout,
        ),
        SwitchRefusal::OpenIn(folder) => GitProblem {
            output: home_path(folder),
            ..problem(
                Msg::BranchSwitchOpenElsewhere { branch },
                Msg::BranchSwitchOpenElsewhereAbout,
            )
        },
    }
}

pub(crate) fn of_a_switch(branch: &BranchName, error: ChangesError, cx: &App) -> GitProblem {
    let branch = branch.to_string();
    if let ChangesError::SwitchRefused { why, output } = &error {
        return GitProblem {
            words_of_git: output.as_str().to_owned().into(),
            ..of_a_refusal(branch, why, cx)
        };
    }
    let (title, about, output) = match &error {
        ChangesError::Failed { output } => (
            Msg::BranchNotSwitched { branch },
            Msg::BranchNotSwitchedAbout,
            output.as_str().to_owned(),
        ),
        ChangesError::HookFailedAfterSwitch { output } => (
            Msg::BranchHookAfterSwitch { branch },
            Msg::BranchHookAfterSwitchAbout,
            output.as_str().to_owned(),
        ),
        ChangesError::HookStoppedAfterSwitch => (
            Msg::BranchHookStopped { branch },
            Msg::BranchHookStoppedAbout,
            String::new(),
        ),
        ChangesError::Stopped => (
            Msg::BranchNotSwitched { branch },
            Msg::BranchSwitchStoppedAbout,
            String::new(),
        ),
        ChangesError::Busy => (Msg::GitBusy, Msg::BranchNotSwitchedYet, String::new()),
        _ => return single(error),
    };
    GitProblem {
        output: output.into(),
        ..problem(title, about)
    }
}

pub(crate) fn title(trouble: &CommitTrouble) -> Option<Msg> {
    match trouble {
        CommitTrouble::LooksSecret { .. } => Some(Msg::GitNeedsAnswer),
        CommitTrouble::Hook { name, .. } => Some(Msg::GitHook {
            name: name.to_string(),
        }),
        CommitTrouble::HeadMoved { commit, .. } => Some(Msg::GitHeadMoved {
            commit: commit.to_string(),
        }),
        CommitTrouble::Problems(problems) => problems.first().map(|first| first.title.clone()),
    }
}

pub(crate) fn environment_of(path: &WorkspacePath) -> Option<DocPath> {
    path.document()
        .filter(|document| document.kind() == DocKind::Environment)
}

fn found(secrets: &SecretsInCommit) -> Vec<LooksSecret> {
    let secret = |found: &pirap_application::session::SecretInCommit| LooksSecret {
        place: match &found.place {
            FindingPlace::Field { place, .. } => SecretPlace::Name(place_name(place)),
            FindingPlace::Line(line) => SecretPlace::Line(*line),
        },
        file: FilePath::from(&found.file),
        can_be_opened: environment_of(&found.file).is_some(),
    };
    secrets.found.iter().map(secret).collect()
}

pub(crate) fn question(secrets: &SecretsInCommit) -> CommitTrouble {
    CommitTrouble::LooksSecret {
        values: found(secrets),
        lines_of_the_message: secrets.in_message.iter().map(|found| found.line).collect(),
        too_large: (secrets.too_large_to_search.iter())
            .map(FilePath::from)
            .collect(),
    }
}

pub(crate) fn after_a_hook(hook: &ChangedByHook, cx: &App) -> CommitTrouble {
    let mut problems = Vec::new();
    match &hook.secrets {
        Some(secrets) => {
            let in_message = secrets.in_message.iter();
            let places: Vec<String> = found(secrets)
                .iter()
                .map(|value| place_line(value, cx))
                .chain(in_message.map(|found| line_of_the_message(found.line, cx)))
                .collect();
            if !places.is_empty() {
                problems.push(GitProblem {
                    output: places.join("\n").into(),
                    ..problem(Msg::GitHookAddedSecrets, Msg::GitHookAddedAbout)
                });
            }
            let not_checked = &secrets.too_large_to_search;
            if !not_checked.is_empty() {
                let files: Vec<String> = not_checked.iter().map(ToString::to_string).collect();
                problems.push(GitProblem {
                    output: files.join("\n").into(),
                    ..problem(Msg::GitHookNotChecked, Msg::GitHookNotCheckedAbout)
                });
            }
        }
        None => problems.push(problem(Msg::GitHookNotChecked, Msg::GitHookNotCheckedAbout)),
    }
    if !hook.private.is_empty() {
        let files: Vec<String> = (hook.private.iter())
            .map(|file| file.path.to_string())
            .collect();
        problems.push(GitProblem {
            output: files.join("\n").into(),
            ..problem(Msg::GitHookAddedPrivate, Msg::GitHookAddedAbout)
        });
    }
    if hook.index_is_behind {
        problems.push(index_behind());
    }
    CommitTrouble::Problems(problems)
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use pirap_application::session::SecretInMessage;

    use super::*;

    fn titles(hook: &ChangedByHook, cx: &mut TestAppContext) -> Vec<Msg> {
        cx.update(|cx| {
            let CommitTrouble::Problems(problems) = after_a_hook(hook, cx) else {
                return Vec::new();
            };
            problems.into_iter().map(|problem| problem.title).collect()
        })
    }

    #[gpui_kit::test]
    fn a_hook_that_only_tidies_up_is_no_problem(cx: &mut TestAppContext) {
        let mut hook = ChangedByHook {
            secrets: Some(SecretsInCommit::default()),
            private: Vec::new(),
            index_is_behind: false,
        };
        assert_eq!(titles(&hook, cx), []);
        hook.index_is_behind = true;
        assert_eq!(titles(&hook, cx), [Msg::GitIndexBehind]);
        hook.secrets = None;
        let unchecked = [Msg::GitHookNotChecked, Msg::GitIndexBehind];
        assert_eq!(titles(&hook, cx), unchecked);
        let file = "pirap/environments/dev.yaml".parse();
        hook.secrets = Some(SecretsInCommit {
            too_large_to_search: vec![file.expect("a file of the workspace")],
            ..SecretsInCommit::default()
        });
        assert_eq!(titles(&hook, cx), unchecked);
    }

    #[gpui_kit::test]
    fn a_secret_that_a_hook_put_in_the_message_is_told(cx: &mut TestAppContext) {
        let hook = ChangedByHook {
            secrets: Some(SecretsInCommit {
                in_message: vec![SecretInMessage {
                    line: 3,
                    copy_of: None,
                }],
                ..SecretsInCommit::default()
            }),
            private: Vec::new(),
            index_is_behind: false,
        };
        cx.update(|cx| {
            let CommitTrouble::Problems(problems) = after_a_hook(&hook, cx) else {
                panic!("it is a problem");
            };
            assert_eq!(problems[0].title, Msg::GitHookAddedSecrets);
            assert_eq!(problems[0].output, "Commit message: line 3");
        });
    }
}
