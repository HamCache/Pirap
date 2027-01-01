#![forbid(unsafe_code)]

mod badge;
mod banner;
mod button;
mod code_editor;
mod dropdown;
mod empty;
mod field;
mod key_values;
mod markdown_editor;
mod markdown_view;
mod menu;
mod modal;
mod sidebar;
mod split;
mod switch;
mod table;
mod tabs;
mod text_area;
mod tip;
mod toast;
mod utilities;
mod variable_card;
mod variable_field;

pub use badge::{chip, count_badge, dot, menu_badge};
pub use banner::{Note, Tone, banner, notes, problem, problem_with};
pub use button::{Button, ButtonKind, IconButton, Press};
pub use code_editor::{
    CodeEditor, CodeEvent, CodeLanguage, CodeProblem, CodeText, JsonBreak, Suggestion, Suggestions,
    formatted_json,
};
pub use dropdown::{Choice, Dropdown, DropdownLook};
pub use empty::Notice;
pub use field::{Check, Field};
pub use key_values::{
    KeyValue, KeyValueColumns, KeyValues, KeyValuesEvent, RowId, RowValue, text_switch,
};
pub use markdown_editor::{
    MarkdownEditor, MarkdownEvent, MarkdownPanes, MarkdownStatus, MarkdownTool,
};
pub use markdown_view::MarkdownView;
pub use menu::{ContextMenu, MenuEvent, MenuItem, MenuKeys, MenuTone};
pub use modal::{Modal, ModalFocus, ModalFrame, ModalKind, when_a_modal_opens};
pub use sidebar::{SideRow, Sidebar, SidebarEvent, heading};
pub use split::{Split, SplitDirection, SplitEvent, SplitPanes, SplitShares};
pub use switch::{Switch, SwitchChoice};
pub use table::{Columns, Track};
pub use tabs::{Mark, Segment, Segments, TabChoice, TabRow};
pub use text_area::{EnterKey, TextArea};
pub use tip::tip;
pub use toast::{Offer, Toast, Toasts};
pub use utilities::{
    KeyScroll, LeavePopup, Named, POPUP_CONTEXT, PopupSide, Reach, Scrolled, code, focus_ring,
    popup, rich, rich_on_muted, spoken, styled, words,
};
pub use variable_card::{
    CardAnswer, CardContent, CardEvent, CardHolder, CardInUse, CardOutcome, CardQuestion, CardSide,
    CardSlot, CardStanding, CardValue, CopiedSecret, FollowedByACard, NoCollection, VariableCard,
};
pub use variable_field::{
    HoldsVariables, KnownNames, VariableEvent, VariableField, VariablePlace, VariableText,
};
