use pirap_application::EditError;
use pirap_application::ports::{
    AppStoreError, ExposedFile, ExternalFileError, HistoryError, SettingsProblem, StoreError,
};
use pirap_application::session::SessionError;
use pirap_domain::DocPath;
use pirap_domain::env_file::{BrokenReason, ImportError};
use pirap_text::{Msg, digits};

use crate::screens::choose::model::TroubleReason;
use crate::screens::environment::model::{BrokenFile, ImportProblem, ImportReason, WriteFailure};
use crate::screens::settings::model::BrokenSettings;
use crate::shared::{Exposed, Leak, home_path};

pub(crate) fn leak_of_a_save(error: &SessionError) -> Option<Leak> {
    let SessionError::Store(StoreError::NotPrivate { file, reason }) = error else {
        return None;
    };
    Some(Leak {
        file: file.clone(),
        reason: *reason,
    })
}

pub(crate) fn leak_of_the_history(error: &SessionError) -> Option<Leak> {
    let SessionError::History(HistoryError::NotPrivate { file, reason }) = error else {
        return None;
    };
    Some(Leak {
        file: file.clone(),
        reason: *reason,
    })
}

const SETTINGS: &str = "settings.yaml";
const DRAFTS: &str = "drafts/";

pub(crate) struct NewerDraft {
    pub branch_folder: String,
    pub document: DocPath,
}

pub(crate) fn newer_draft(error: &SessionError) -> Option<NewerDraft> {
    let SessionError::Store(StoreError::NewerFormat { file, .. }) = error else {
        return None;
    };
    let (branch_folder, file) = file.strip_prefix(DRAFTS)?.split_once('/')?;
    let document = match file.strip_suffix(".secret") {
        Some(stem) => format!("{stem}.yaml").parse(),
        None => file.parse(),
    };
    Some(NewerDraft {
        branch_folder: branch_folder.to_owned(),
        document: document.ok()?,
    })
}

pub(crate) fn of_exposed_files(files: &[ExposedFile]) -> Option<Exposed> {
    let first = files.first()?;
    let first = Leak {
        file: first.file.clone(),
        reason: first.reason,
    };
    Some(Exposed {
        files: files.len(),
        first,
    })
}

pub(crate) fn tell(exposed: &Exposed) -> Msg {
    let count = digits(exposed.files);
    let file = exposed.first.file.clone();
    match exposed.first.command() {
        Some(command) => Msg::LeakFoundTracked {
            count,
            command,
            file,
        },
        None => Msg::LeakFoundOpen {
            count,
            rule: exposed.first.rule(),
            file,
        },
    }
}

pub(crate) fn of_a_folder(error: &StoreError) -> TroubleReason {
    match error {
        StoreError::NotFound(_) => TroubleReason::NotFound,
        StoreError::Permission(_) => TroubleReason::NoPermission,
        StoreError::NewerFormat { needed, .. } => TroubleReason::NewerFormat(*needed),
        StoreError::Conflict { .. }
        | StoreError::Parse { .. }
        | StoreError::UnsupportedKind(_)
        | StoreError::Symlink(_)
        | StoreError::NotPrivate { .. }
        | StoreError::DiskFull
        | StoreError::Io { .. } => TroubleReason::Unreadable,
    }
}

pub(crate) fn of_opening(error: &SessionError) -> TroubleReason {
    match error {
        SessionError::Store(error) => of_a_folder(error),
        SessionError::App(_)
        | SessionError::Git(_)
        | SessionError::History(_)
        | SessionError::Watch(_)
        | SessionError::ExternalFile(_)
        | SessionError::Import(_)
        | SessionError::Edit(_)
        | SessionError::Name(_)
        | SessionError::NotOpen(_)
        | SessionError::NoSuchSource(_)
        | SessionError::TitleTaken
        | SessionError::NameLooksSecret
        | SessionError::NoValue(_)
        | SessionError::TwoVariablesShareAName(_)
        | SessionError::SecretsUnread(_)
        | SessionError::NoSuchField(_)
        | SessionError::HeaderSetNameEmpty
        | SessionError::HeaderSetNameTaken
        | SessionError::NoSuchHeaderSet
        | SessionError::BranchMoved => TroubleReason::Unreadable,
    }
}

pub(crate) fn of_a_file(error: &StoreError) -> BrokenFile {
    match error {
        StoreError::Parse { line, .. } => BrokenFile::Invalid { line: *line },
        StoreError::NewerFormat { needed, .. } => BrokenFile::NewerFormat(*needed),
        StoreError::Permission(_) => BrokenFile::NoPermission,
        StoreError::Symlink(_) => BrokenFile::Link,
        StoreError::Conflict { .. }
        | StoreError::UnsupportedKind(_)
        | StoreError::NotFound(_)
        | StoreError::NotPrivate { .. }
        | StoreError::DiskFull
        | StoreError::Io { .. } => BrokenFile::Unreadable,
    }
}

pub(crate) fn of_the_settings(error: &AppStoreError) -> BrokenSettings {
    match error {
        AppStoreError::BrokenSettings { problem, .. } => match problem {
            SettingsProblem::Unreadable { line } => BrokenSettings::Invalid { line: *line },
            SettingsProblem::NewerFormat { needed } => BrokenSettings::NewerFormat(*needed),
        },
        AppStoreError::Permission(_) => BrokenSettings::NoPermission,
        AppStoreError::DiskFull | AppStoreError::Io { .. } => {
            BrokenSettings::Invalid { line: None }
        }
    }
}

pub(crate) fn of_an_import(error: &SessionError) -> ImportProblem {
    let plain = |reason| ImportProblem { line: None, reason };
    match error {
        SessionError::Import(ImportError::Broken { line, reason, .. }) => ImportProblem {
            line: Some(*line),
            reason: match reason {
                BrokenReason::UnclosedQuote => ImportReason::UnclosedQuote,
                BrokenReason::UnclosedCommand => ImportReason::UnclosedCommand,
                BrokenReason::TextAfterQuote => ImportReason::TextAfterQuote,
                BrokenReason::NotAnAssignment | BrokenReason::NotNamesAndValues => {
                    ImportReason::NotAPair
                }
                BrokenReason::UnexpectedEnd => ImportReason::EndsEarly,
                BrokenReason::Syntax => ImportReason::Syntax,
                BrokenReason::WrongType => ImportReason::WrongType,
                BrokenReason::TooDeep => ImportReason::TooDeep,
                BrokenReason::TooManyAliases => ImportReason::TooManyAliases,
                BrokenReason::NoServices => ImportReason::NoServices,
            },
        },
        SessionError::Import(ImportError::TooLarge { .. })
        | SessionError::ExternalFile(ExternalFileError::TooLarge { .. }) => {
            plain(ImportReason::TooLarge)
        }
        SessionError::Import(ImportError::UnsupportedKind(_)) => plain(ImportReason::NotThisFormat),
        SessionError::ExternalFile(ExternalFileError::NotFound(_)) => plain(ImportReason::Missing),
        SessionError::ExternalFile(ExternalFileError::OutsideWorkspace(_)) => {
            plain(ImportReason::OutsideWorkspace)
        }
        SessionError::ExternalFile(ExternalFileError::Permission(_)) => {
            plain(ImportReason::NoPermission)
        }
        SessionError::ExternalFile(ExternalFileError::NotText(_)) => plain(ImportReason::NotText),
        SessionError::ExternalFile(ExternalFileError::DiskFull | ExternalFileError::Io { .. })
        | SessionError::Store(_)
        | SessionError::App(_)
        | SessionError::Git(_)
        | SessionError::History(_)
        | SessionError::Watch(_)
        | SessionError::Edit(_)
        | SessionError::Name(_)
        | SessionError::NotOpen(_)
        | SessionError::NoSuchSource(_)
        | SessionError::TitleTaken
        | SessionError::NameLooksSecret
        | SessionError::NoValue(_)
        | SessionError::TwoVariablesShareAName(_)
        | SessionError::SecretsUnread(_)
        | SessionError::NoSuchField(_)
        | SessionError::HeaderSetNameEmpty
        | SessionError::HeaderSetNameTaken
        | SessionError::NoSuchHeaderSet
        | SessionError::BranchMoved => plain(ImportReason::Unreadable),
    }
}

pub(crate) fn of_an_export(error: &SessionError) -> WriteFailure {
    match error {
        SessionError::ExternalFile(ExternalFileError::Permission(_)) => WriteFailure::ReadOnly,
        SessionError::ExternalFile(ExternalFileError::Io { kind, .. })
            if *kind == std::io::ErrorKind::ReadOnlyFilesystem =>
        {
            WriteFailure::ReadOnly
        }
        SessionError::ExternalFile(ExternalFileError::DiskFull) => WriteFailure::DiskFull,
        SessionError::ExternalFile(_)
        | SessionError::Import(_)
        | SessionError::Store(_)
        | SessionError::App(_)
        | SessionError::Git(_)
        | SessionError::History(_)
        | SessionError::Watch(_)
        | SessionError::Edit(_)
        | SessionError::Name(_)
        | SessionError::NotOpen(_)
        | SessionError::NoSuchSource(_)
        | SessionError::TitleTaken
        | SessionError::NameLooksSecret
        | SessionError::NoValue(_)
        | SessionError::TwoVariablesShareAName(_)
        | SessionError::SecretsUnread(_)
        | SessionError::NoSuchField(_)
        | SessionError::HeaderSetNameEmpty
        | SessionError::HeaderSetNameTaken
        | SessionError::NoSuchHeaderSet
        | SessionError::BranchMoved => WriteFailure::Other,
    }
}

pub(crate) fn words(error: &SessionError, saving: Option<&DocPath>) -> Msg {
    let other = || match saving {
        Some(document) => Msg::ToastNotSaved {
            file: document.as_str().to_owned(),
        },
        None => Msg::ToastNotDone,
    };
    match error {
        SessionError::Store(StoreError::NotPrivate { file, .. })
        | SessionError::History(HistoryError::NotPrivate { file, .. }) => Msg::LeakToast {
            file: file.rsplit('/').next().unwrap_or(file).to_owned(),
        },
        SessionError::Store(StoreError::DiskFull)
        | SessionError::App(AppStoreError::DiskFull)
        | SessionError::ExternalFile(ExternalFileError::DiskFull) => Msg::ToastDiskFull,
        SessionError::Store(StoreError::Permission(path))
        | SessionError::App(AppStoreError::Permission(path))
        | SessionError::History(HistoryError::Permission(path))
        | SessionError::ExternalFile(ExternalFileError::Permission(path)) => {
            Msg::ToastNoPermission {
                path: home_path(path).to_string(),
            }
        }
        SessionError::Store(StoreError::NewerFormat { file, .. }) if saving.is_none() => {
            Msg::ToastNewerFormat {
                file: format!("pirap/{file}"),
            }
        }
        SessionError::Store(StoreError::Parse { file, .. }) if file.starts_with(DRAFTS) => {
            Msg::ToastDraftUnread {
                file: format!("pirap/{file}"),
            }
        }
        SessionError::App(AppStoreError::BrokenSettings {
            path,
            problem: SettingsProblem::NewerFormat { .. },
        }) if path.ends_with(SETTINGS) => Msg::ToastNewerFormat {
            file: SETTINGS.to_owned(),
        },
        SessionError::TitleTaken
        | SessionError::TwoVariablesShareAName(_)
        | SessionError::Edit(EditError::NameTaken(_)) => Msg::ToastNameTaken,
        SessionError::NameLooksSecret => Msg::ToastNameSecret,
        SessionError::NoValue(name) => Msg::ToastNoValue {
            name: name.to_string(),
        },
        SessionError::BranchMoved => Msg::ToastBranchMoved,
        SessionError::SecretsUnread(error) => unread_secrets(error).unwrap_or_else(other),
        SessionError::NoSuchSource(document) => Msg::ToastSourceGone {
            file: format!("{}.yaml", document.file_stem()),
        },
        SessionError::App(AppStoreError::BrokenSettings {
            problem: SettingsProblem::NewerFormat { .. },
            ..
        }) => Msg::ToastNewerAnswers,
        SessionError::Watch(_) => Msg::ToastNotWatched,
        SessionError::HeaderSetNameEmpty => Msg::ToastHeaderSetNameEmpty,
        SessionError::HeaderSetNameTaken => Msg::ToastHeaderSetNameTaken,
        SessionError::NoSuchHeaderSet => Msg::ToastHeaderSetGone,
        SessionError::Store(_)
        | SessionError::App(_)
        | SessionError::Git(_)
        | SessionError::History(_)
        | SessionError::ExternalFile(_)
        | SessionError::Import(_)
        | SessionError::Edit(_)
        | SessionError::Name(_)
        | SessionError::NoSuchField(_)
        | SessionError::NotOpen(_) => other(),
    }
}

fn unread_secrets(error: &StoreError) -> Option<Msg> {
    let below = |file: &str| format!("pirap/{file}");
    match error {
        StoreError::NewerFormat { file, .. } => Some(Msg::ToastSecretsNewer { file: below(file) }),
        StoreError::Parse { file, .. } => Some(Msg::ToastSecretsUnread { file: below(file) }),
        StoreError::Permission(path)
        | StoreError::Symlink(path)
        | StoreError::NotFound(path)
        | StoreError::Io { path, .. } => Some(Msg::ToastSecretsUnread {
            file: home_path(path).to_string(),
        }),
        StoreError::Conflict { .. }
        | StoreError::UnsupportedKind(_)
        | StoreError::NotPrivate { .. }
        | StoreError::DiskFull => None,
    }
}
