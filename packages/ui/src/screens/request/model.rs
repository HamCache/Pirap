use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::SharedString;
use pirap_application::ports::{PackageQuestion, ScriptMoment, VaultQuestion};
use pirap_application::session::HeaderSetAt;
use pirap_application::session::{
    AroundGroup, AroundRequest, CertificatePart, EditPlace, HostQuestion, KeptOfTheBody,
    MovePreview, NewName, PageAccess, Place, RequestItem, RequestMenu, RowFiles, SecretFieldView,
    SecretOfACollection, Step, TokenView, TreeKind, UnreadyFile, VariablesText,
};
use pirap_components::RowId;
use pirap_components::{CardAnswer, CardSide};
use pirap_domain::request::{Body, Request, RequestSettings};
use pirap_domain::{
    AuthData, CertificateId, CertificateRow, Delivery, DocPath, Group, HeaderEntry, LoggedEntry,
    Presets, RedactedText, SecretSlot, SecretValue, VarName,
};
use pirap_text::Msg;

use super::outcome::{Got, Reply};
use crate::desk::pages::PageToOpen;
use crate::screens::environment::model::{BrokenFile, VariableRow};
use crate::shared::variables::Variables;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RequestModel {
    pub menu: RequestMenu,
    pub page: Option<Page>,
    pub notice: Option<RequestNotice>,
    pub question: Option<Question>,
    pub from_tree: TreeNotes,
}

impl RequestModel {
    pub fn variables(&self) -> Variables<'_> {
        let page = self.page.as_ref();
        let group = page.and_then(|page| Some((page, page.group.as_ref()?)));
        Variables {
            document: group.map(|(page, _)| &page.item.path),
            place: group.and_then(|(page, _)| page.place.as_ref()),
            rows: group.map_or(&[], |(_, group)| &group.rows),
            is_loading: false,
            is_read_only: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub item: RequestItem,
    pub place: Option<EditPlace>,
    pub request: Request,
    pub around: AroundRequest,
    pub unready_files: BTreeMap<String, UnreadyFile>,
    pub secrets: Vec<SecretFieldView>,
    pub reply: Reply,
    pub drawn: Option<DrawnPage>,
    pub downloading: Option<Downloading>,
    pub is_in_the_lock: bool,
    pub token: Option<TokenModel>,
    pub schema_load: Reply,
    pub groups: Vec<SharedString>,
    pub broken: Option<BrokenFile>,
    pub group: Option<Box<GroupPage>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnPage {
    pub to_open: Option<Rc<PageToOpen>>,
    pub access: PageAccess,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupPage {
    pub group: Group,
    pub around: AroundGroup,
    pub secrets: Vec<SecretOfACollection>,
    pub certificate_files: Vec<RowFiles>,
    pub rows: Vec<VariableRow>,
    pub as_text: Option<VariablesText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Downloading {
    pub moment: ScriptMoment,
    pub done: u64,
    pub total: Option<u64>,
    pub number: usize,
    pub of: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TokenModel {
    pub view: Option<TokenView>,
    pub getting: Reply,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestNotice {
    ChangedOutside,
    DeletedOutside,
    BrokenOutside,
    Saved(SavedAs),
    ToFix(ToFix),
    Reopened(KeptOfTheBody),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedAs {
    NotSecret,
    Plainly,
    Moved { count: usize, group: SharedString },
    AsTyped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaving {
    pub delivery: Delivery,
    pub source: Option<Source>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    File(String),
    Document { part: Option<Part>, home: Home },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Auth,
    Proxy,
    Certificate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Home {
    ThisRequest,
    Globals,
    Environment(String),
    Collection(String),
    Folder(String),
    Other(String),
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
    NewHost {
        question: u64,
        path: DocPath,
        name: SharedString,
        leaving: Vec<Leaving>,
    },
    Vault {
        question: u64,
        path: DocPath,
        asked: Box<VaultQuestion>,
    },
    Packages {
        question: u64,
        path: DocPath,
        asked: Box<PackageQuestion>,
    },
    PageHost {
        question: u64,
        name: SharedString,
        counts_in: Option<Home>,
        asked: HostQuestion,
    },
    Changes {
        name: SharedString,
        rows: Vec<ChangedField>,
    },
    TreeAcross {
        name: SharedString,
        group: SharedString,
        is_copy: bool,
        told: Box<MovePreview>,
    },
    HeaderSetName {
        path: DocPath,
        of: Option<HeaderSetAt>,
    },
    DeleteHeaderSet {
        path: DocPath,
        set: HeaderSetAt,
    },
    DeleteFromTree {
        path: DocPath,
        name: SharedString,
        kind: TreeKind,
        has_draft: bool,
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
    pub moves_first: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedField {
    pub kind: Msg,
    pub name: Msg,
    pub values: Vec<GuardedValue>,
    pub lines: Vec<(usize, SharedString)>,
    pub spot: Option<Spot>,
    pub can_be_moved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedValue {
    pub secret: SecretValue,
    pub becomes: Option<SharedString>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Script { moment: ScriptMoment, line: u32 },
    Docs { line: usize },
    HeaderNote { row: usize },
    ParamNote { row: usize },
    BodyNote { row: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToFix {
    pub number: u64,
    pub first: usize,
    pub moved: usize,
    pub group: SharedString,
    pub places: Vec<Option<Spot>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedField {
    pub field: SharedString,
    pub from: SharedString,
    pub to: SharedString,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardCommand {
    Open {
        path: DocPath,
        name: VarName,
    },
    Close,
    Save {
        side: CardSide,
        value: SecretValue,
        answer: Option<CardAnswer>,
    },
    Undo(Vec<CardSide>),
    Reveal(CardSide),
    Copy(CardSide),
    Clear,
    OpenPage(DocPath),
}

#[derive(Debug, Clone, PartialEq)]
pub enum RequestCommand {
    Card(CardCommand),
    Create,
    Reopen(Arc<LoggedEntry<RedactedText>>),
    CloseReopenedLine(DocPath),
    CreateExample,
    Show(DocPath),
    Keep(DocPath),
    KeepTyped,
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
    Send(DocPath),
    Stop {
        path: DocPath,
        by: StoppedBy,
    },
    StopAsking {
        path: DocPath,
        by: StoppedBy,
    },
    AnswerVault {
        question: u64,
        is_agreed: bool,
    },
    OpenPackageLock,
    AnswerPackages {
        question: u64,
        is_agreed: bool,
    },
    AnswerNewHost {
        question: u64,
        is_agreed: bool,
    },
    Secret(SecretCommand),
    Token(TokenCommand),
    LoadSchema(DocPath),
    StopSchema(DocPath),
    LookAtThePage(DocPath),
    LookAwayFromThePage(DocPath),
    AnswerPageHost {
        question: u64,
        is_agreed: bool,
    },
    ChoosePageHostsAgain(DocPath),
    StopPageHosts(DocPath),
    OpenEnvironment,
    ShowInFinder(DocPath),
    OpenLink(String),
    SayAnswerNotSaved(PathBuf),
    SaveAnswer {
        got: Got,
        file: PathBuf,
    },
    ChooseFile {
        place: EditPlace,
        wanted: FilePlace,
        file: PathBuf,
    },
    Certificate {
        path: DocPath,
        change: CertificateChange,
    },
    LeaveQuestion,
    AskHeaderSetName {
        path: DocPath,
        of: Option<HeaderSetAt>,
    },
    AskToDeleteHeaderSet {
        path: DocPath,
        set: HeaderSetAt,
    },
    ChangeHeaderSets {
        path: DocPath,
        change: HeaderSetChange,
    },
    Tree(TreeCommand),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeCommand {
    CreateCollection(NewName),
    CreateRequest {
        into: DocPath,
        name: NewName,
    },
    CreateFolder {
        into: DocPath,
        name: NewName,
    },
    Rename {
        path: DocPath,
        name: NewName,
    },
    Duplicate {
        path: DocPath,
        name: NewName,
    },
    AskToDelete(DocPath),
    Delete(DocPath),
    ChooseWhereToMove(DocPath),
    LeaveTheMove,
    Move {
        item: DocPath,
        place: Place,
    },
    DuplicateInto {
        item: DocPath,
        name: NewName,
        into: DocPath,
    },
    ConfirmAcross,
    Step {
        item: DocPath,
        step: Step,
    },
    UndoMove,
    ForgetTheNote,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreeNotes {
    pub moving: Option<Moving>,
    pub note: Option<MoveNote>,
    pub landing: Option<Landing>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landing {
    pub path: DocPath,
    pub number: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moving {
    pub item: DocPath,
    pub name: SharedString,
    pub places: Vec<Destination>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    pub path: DocPath,
    pub name: SharedString,
    pub level: usize,
    pub is_here: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MoveNote {
    pub words: Msg,
    pub can_undo: bool,
    pub number: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderSetChange {
    Add(String),
    Rename { from: HeaderSetAt, to: String },
    Delete(HeaderSetAt),
}

pub fn chosen_for_a_set(headers: &[HeaderEntry]) -> Vec<HeaderEntry> {
    let chosen = headers.iter();
    let chosen = chosen.filter(|header| header.enabled && !header.name.trim().is_empty());
    chosen.cloned().collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretCommand {
    Reveal {
        path: DocPath,
        slot: SecretSlot,
        is_to_type: bool,
    },
    Copy {
        path: DocPath,
        slot: SecretSlot,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenCommand {
    Get(DocPath),
    Stop(DocPath),
    Forget(DocPath),
}

pub struct RowIsGone;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilePlace {
    Body,
    Row(RowId),
    Certificate(CertificatePart),
    RowOfCertificates {
        row: CertificateId,
        part: CertificatePart,
    },
    Again(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CertificateChange {
    Add,
    Move { row: CertificateId, to: usize },
    Remove(CertificateId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoppedBy {
    TheButton,
    TheKey,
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
    Presets(Presets),
    GroupName(String),
    Certificates(Vec<CertificateRow>),
    BeforeRequest(String),
    AfterResponse(String),
    Docs(String),
    Version(String),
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
    Fix { not_secret: Vec<usize> },
    Show { not_secret: Vec<usize>, at: usize },
}
