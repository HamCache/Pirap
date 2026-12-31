mod changes;
mod choose;
mod command;
mod environment;
mod file_rows;
mod git;
mod history;
mod leak;
mod leaving;
mod settings;

use gpui_kit::SharedString;
use pirap_application::ports::FoundFile;
use pirap_domain::{DocPath, HistoryMenu, WorkspaceRoot};

pub use changes::{
    ChangeKind, ChangedFile, ChangedFiles, ChangesView, CommitTrouble, Diff, DiffRow, FileChoice,
    FilePath, GitModel, GitPlace, GitProblem, GitWork, LastCommit, Lines, LooksSecret, OpenedFile,
    SecretPlace, Side, SwitchTrouble, Unfinished,
};
pub use choose::{Chooser, Recent, Trouble, TroubleReason};
pub use command::{Command, Outbox, Requests};
pub use environment::{
    Access, BrokenFile, Change, Compared, Deleting, Edit, EnvironmentItem, EnvironmentModel,
    EnvironmentNotice, ExportModel, ExportProblem, ExportRow, ExportedAs, GuardModel, GuardedValue,
    ImportModel, ImportProblem, ImportReason, ImportRow, Imported, Kept, NewVariable, Original,
    Saved, Shown, Source, VariableEdit, VariableKind, VariableRow, WriteFailure,
};
pub use file_rows::{FileRow, Folded, RowKey, RowKind, file_rows, nearest_row, parent_of};
pub use git::{BranchModel, BranchRow, GitView, head_of, tip_of};
pub use history::{HistoryModel, HistoryTrouble, Period, Usage, WhoFilter};
pub use leak::{Exposed, Leak};
pub use leaving::{Leaving, Loss};
pub use settings::{BrokenSettings, Clearing, LimitChange, SettingsModel, SettingsPage, Stored};

use crate::icons::Icon;
use crate::text::Msg;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Menu {
    Request,
    Flows,
    Nfts,
    LoadTest,
    History,
    Environment,
    Git,
    Mcp,
    Settings,
}

impl Menu {
    pub const ALL: [Self; 9] = [
        Self::Request,
        Self::Flows,
        Self::Nfts,
        Self::LoadTest,
        Self::History,
        Self::Environment,
        Self::Git,
        Self::Mcp,
        Self::Settings,
    ];

    pub fn name(self) -> Msg {
        match self {
            Self::Request => Msg::RailRequest,
            Self::Flows => Msg::RailFlows,
            Self::Nfts => Msg::RailNfts,
            Self::LoadTest => Msg::RailLoadTest,
            Self::History => Msg::RailHistory,
            Self::Environment => Msg::RailEnvironment,
            Self::Git => Msg::RailGit,
            Self::Mcp => Msg::RailMcp,
            Self::Settings => Msg::RailSettings,
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Request => Icon::Send,
            Self::Flows => Icon::Flow,
            Self::Nfts => Icon::Shield,
            Self::LoadTest => Icon::Chart,
            Self::History => Icon::History,
            Self::Environment => Icon::Sliders,
            Self::Git => Icon::Commit,
            Self::Mcp => Icon::Plug,
            Self::Settings => Icon::Settings,
        }
    }

    pub fn of_history(menu: HistoryMenu) -> Option<Self> {
        match menu {
            HistoryMenu::Request => Some(Self::Request),
            HistoryMenu::Flows => Some(Self::Flows),
            HistoryMenu::Nfts => Some(Self::Nfts),
            HistoryMenu::LoadTest => Some(Self::LoadTest),
            HistoryMenu::Workspace => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceModel {
    pub root: Option<WorkspaceRoot>,
    pub waiting_for_you: usize,
}

pub fn document_name(document: &DocPath) -> SharedString {
    document.file_stem().to_owned().into()
}

pub fn importable_name(found: &FoundFile, root: &WorkspaceRoot) -> Option<String> {
    let path = match found {
        FoundFile::OpenApi(_) => return None,
        FoundFile::Variables { path, .. } => path,
    };
    let name = path.strip_prefix(root.as_path()).unwrap_or(path);
    Some(name.display().to_string())
}

pub fn home_path(path: &std::path::Path) -> SharedString {
    let short = std::env::home_dir()
        .and_then(|home| path.strip_prefix(home).ok().map(|rest| rest.to_owned()))
        .map(|rest| format!("~/{}", rest.display()));
    short.unwrap_or_else(|| path.display().to_string()).into()
}

pub fn as_written(path: &str) -> SharedString {
    let is_unseen = |letter: char| {
        letter.is_control()
            || matches!(
                letter,
                '\u{ad}'
                    | '\u{61c}'
                    | '\u{180e}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}'
                    | '\u{feff}'
            )
    };
    let shown = |letter: char| {
        if is_unseen(letter) {
            letter.escape_unicode().to_string()
        } else {
            letter.to_string()
        }
    };
    path.chars().map(shown).collect::<String>().into()
}
