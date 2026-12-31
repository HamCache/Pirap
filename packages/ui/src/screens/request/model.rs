use gpui_kit::SharedString;
use pirap_application::session::{EditPlace, NewName, RequestItem, RequestMenu};
use pirap_domain::request::{Body, Request, RequestSettings};
use pirap_domain::{AuthData, DocPath, HeaderEntry, SecretSlot, SecretValue};

use crate::screens::environment::model::BrokenFile;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RequestModel {
    pub menu: RequestMenu,
    pub page: Option<Page>,
    pub notice: Option<RequestNotice>,
    pub question: Option<Question>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub item: RequestItem,
    pub place: Option<EditPlace>,
    pub request: Request,
    pub groups: Vec<SharedString>,
    pub broken: Option<BrokenFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestNotice {
    ChangedOutside,
    DeletedOutside,
    BrokenOutside,
    Saved(SavedAs),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedAs {
    Plainly,
    Moved { count: usize, group: SharedString },
    AsTyped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    Close {
        path: DocPath,
        name: SharedString,
    },
    Discard {
        path: DocPath,
        name: SharedString,
        is_unsaved: bool,
    },
    SaveTo {
        path: DocPath,
        name: SharedString,
        groups: Vec<GroupChoice>,
        first: Option<DocPath>,
    },
    Guard(RequestGuard),
    Changes {
        name: SharedString,
        rows: Vec<ChangedField>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupChoice {
    pub path: DocPath,
    pub title: SharedString,
    pub inside: SharedString,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestGuard {
    pub path: DocPath,
    pub file: SharedString,
    pub group: SharedString,
    pub values: Vec<GuardedField>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedField {
    pub place: SharedString,
    pub value: SecretValue,
    pub can_be_moved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedField {
    pub field: SharedString,
    pub from: SharedString,
    pub to: SharedString,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RequestCommand {
    Create,
    CreateCollection(NewName),
    Show(DocPath),
    Keep(DocPath),
    OpenGroup {
        path: DocPath,
        is_open: bool,
    },
    Edit {
        place: EditPlace,
        change: RequestChange,
    },
    Close(DocPath),
    CloseAnyway {
        path: DocPath,
        keeps_draft: bool,
    },
    SaveAndClose(DocPath),
    Save(DocPath),
    SaveTo {
        path: DocPath,
        into: SaveInto,
        name: NewName,
    },
    AnswerGuard {
        path: DocPath,
        answer: GuardAnswer,
    },
    AskToDiscard(DocPath),
    Discard(DocPath),
    ShowChanges(DocPath),
    UseDraft(DocPath),
    UseFile(DocPath),
    LeaveQuestion,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RequestChange {
    Address(String),
    Method(String),
    Params(Vec<HeaderEntry>),
    PathVariables(Vec<HeaderEntry>),
    Headers(Vec<HeaderEntry>),
    AddedHeadersOff(Vec<String>),
    Body(Body),
    Auth(Option<AuthData>),
    Secret {
        slot: SecretSlot,
        value: SecretValue,
    },
    Settings(Box<RequestSettings>),
    BeforeRequest(String),
    AfterResponse(String),
    Docs(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveInto {
    Group(DocPath),
    NewCollection(NewName),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardAnswer {
    SaveAsItIs,
    Move { not_secret: Vec<usize> },
}
