mod delete;
pub(crate) mod desk;
mod editing;
mod export;
mod guard;
mod import;
mod menus;
pub mod model;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod states;
mod strays;
mod table;

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Entity, FocusHandle, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, ScrollStrategy, SharedString, Subscription, Task,
    UniformListScrollHandle, Window, div, px, uniform_list,
};
use pirap_application::session::NewName;
use pirap_components::{
    Button, ButtonKind, Field, IconButton, ModalFocus, Notice, Reach, SideRow, Tone, banner, chip,
    dot, heading, problem, rich, when_a_modal_opens, words,
};
use pirap_domain::history::ExportFormat;
use pirap_domain::{DocPath, ImportKind, SecretValue, VarName, WorkspaceRoot};
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use crate::screens::environment::model::{
    BrokenFile, EnvironmentModel, EnvironmentNotice, Imported, Saved, Shown,
};
use crate::shared::{Command, LeakOf, Outbox, leak_box};

use editing::Editing;
pub use export::export_failure;
use menus::{MenuOf, OpenMenu};
use strays::Strays;

const COPIED_FOR: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
enum NameFor {
    New,
    Rename(DocPath),
    Copy(DocPath),
}

struct Naming {
    what: NameFor,
    usual: String,
    before: Option<FocusHandle>,
    input: Entity<InputState>,
    problem: Option<Msg>,
    _typing: Subscription,
}

struct Asking {
    focus: ModalFocus,
    not_secret: HashSet<usize>,
    revealed: HashSet<usize>,
}

pub struct EnvironmentScreen {
    pub model: EnvironmentModel,
    outbox: Outbox,
    naming: Option<Naming>,
    named: Option<Naming>,
    editing: Option<Editing>,
    finished: Option<Editing>,
    root: Option<WorkspaceRoot>,
    away: Vec<Editing>,
    waiting: HashMap<WorkspaceRoot, (Vec<Editing>, Option<Naming>)>,
    guard: Option<Asking>,
    export: Option<ModalFocus>,
    deleting: Option<ModalFocus>,
    menu: Option<OpenMenu>,
    copied: Option<(VarName, bool)>,
    copied_until: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    reach: Reach,
    import_scroll: UniformListScrollHandle,
    import_reach: Reach,
    side_reach: Reach,
    side_scroll: UniformListScrollHandle,
    has_copied_command: bool,
    strays: Strays,
    visit: usize,
    _modals: Subscription,
}

impl EnvironmentScreen {
    pub fn new(outbox: Outbox, cx: &mut Context<Self>) -> Self {
        Self {
            model: EnvironmentModel::default(),
            outbox,
            naming: None,
            named: None,
            editing: None,
            finished: None,
            root: None,
            away: Vec::new(),
            waiting: HashMap::new(),
            guard: None,
            export: None,
            deleting: None,
            menu: None,
            copied: None,
            copied_until: None,
            scroll: UniformListScrollHandle::new(),
            reach: Reach::default(),
            import_scroll: UniformListScrollHandle::new(),
            import_reach: Reach::default(),
            side_reach: Reach::default(),
            side_scroll: UniformListScrollHandle::new(),
            has_copied_command: false,
            strays: Strays::default(),
            visit: 0,
            _modals: when_a_modal_opens(cx, |screen, cx| {
                screen.menu = None;
                cx.notify();
            }),
        }
    }

    #[cfg(feature = "perf")]
    pub fn list(&self) -> UniformListScrollHandle {
        self.scroll.clone()
    }

    pub fn set(&mut self, model: EnvironmentModel, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_what_the_new_model_ends(&model, window, cx);
        let asking = self.guard.take_if(|_| model.guard.is_none());
        let ended = [
            asking.map(|asking| asking.focus),
            self.export.take_if(|_| model.export.is_none()),
            self.deleting.take_if(|_| model.deleting.is_none()),
        ];
        for focus in ended.into_iter().flatten() {
            focus.close(window, cx);
        }
        if model.guard.is_some() && (self.guard.is_none() || self.model.guard != model.guard) {
            let asking = self.guard.take();
            let focus = asking.map(|asking| asking.focus);
            self.guard = Some(Asking {
                focus: focus.unwrap_or_else(|| ModalFocus::open(window, cx)),
                not_secret: HashSet::new(),
                revealed: HashSet::new(),
            });
        }
        if model.export.is_some() && self.export.is_none() {
            self.export = Some(ModalFocus::open(window, cx));
        }
        if model.deleting.is_some() && self.deleting.is_none() {
            self.deleting = Some(ModalFocus::open(window, cx));
        }
        if self.model.shown != model.shown {
            self.visit += 1;
            self.scroll = UniformListScrollHandle::new();
            self.reach = Reach::default();
            let mut items = model.items.iter();
            let shown = items.position(|item| model.shown.as_ref() == Some(&item.path));
            if let Some(shown) = shown {
                self.side_scroll
                    .scroll_to_item(shown, ScrollStrategy::Nearest);
            }
        }
        if self.model.import.is_none() && model.import.is_some() {
            self.import_scroll = UniformListScrollHandle::new();
            self.import_reach = Reach::default();
        }
        self.has_copied_command &=
            self.model.leak == model.leak && self.model.exposed == model.exposed;
        if self.model.shown != model.shown || self.model.strays != model.strays {
            self.strays = Strays::default();
        }
        self.model = model;
        self.open_what_waited();
        self.keep_menu_open(window, cx);
        cx.notify();
    }

    pub fn is_naming(&self) -> bool {
        self.naming.is_some()
    }

    pub fn unused_name(&self, cx: &App) -> Option<SharedString> {
        let elsewhere = self
            .waiting
            .values()
            .filter_map(|(_, naming)| naming.as_ref());
        self.naming.iter().chain(elsewhere).find_map(|naming| {
            let typed = naming.input.read(cx).value();
            let typed = typed.trim();
            let is_new = !typed.is_empty() && typed != naming.usual;
            is_new.then(|| typed.to_owned().into())
        })
    }

    pub fn has_modal(&self) -> bool {
        self.guard.is_some() || self.export.is_some() || self.deleting.is_some()
    }

    pub fn visit(&self) -> usize {
        self.visit
    }

    pub fn reveal(
        &mut self,
        document: &DocPath,
        name: &VarName,
        value: SecretValue,
        visit: usize,
        cx: &mut Context<Self>,
    ) {
        let row = self.model.rows.iter_mut().find(|row| row.name == *name);
        let is_same_visit = self.visit == visit && self.model.shown.as_ref() == Some(document);
        if let Some(row) = row.filter(|_| is_same_visit) {
            row.value = Shown::Revealed(value);
            cx.notify();
        }
    }

    pub fn copied(&mut self, name: VarName, is_done: bool, cx: &mut Context<Self>) {
        self.copied = Some((name, is_done));
        self.copied_until = Some(cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = screen.update(cx, |screen, cx| {
                screen.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        let _ = self.finish_edit(cx);
        self.visit += 1;
        for row in &mut self.model.rows {
            if matches!(row.value, Shown::Revealed(_)) {
                row.value = Shown::Hidden;
            }
        }
        self.strays = Strays::default();
        cx.notify();
    }

    pub fn enter(&mut self, root: WorkspaceRoot, cx: &mut Context<Self>) {
        self.away.extend(self.editing.take());
        let typed = (std::mem::take(&mut self.away), self.naming.take());
        (self.finished, self.named) = (None, None);
        self.leave(cx);
        if let Some(before) = self.root.replace(root.clone()) {
            self.waiting.insert(before, typed);
        }
        (self.away, self.naming) = self.waiting.remove(&root).unwrap_or_default();
    }

    fn free_title(&self, title: &str) -> String {
        let is_free = |wanted: &String| {
            let mut items = self.model.items.iter();
            items.all(|item| item.title.to_lowercase() != wanted.to_lowercase())
        };
        (2_u32..)
            .map(|number| format!("{title} {number}"))
            .find(is_free)
            .unwrap_or_default()
    }

    fn start_naming(&mut self, what: NameFor, window: &mut Window, cx: &mut Context<Self>) {
        let before = window.focused(cx);
        let usual = match &what {
            NameFor::New => String::new(),
            NameFor::Rename(document) => self.model.title(document).to_string(),
            NameFor::Copy(document) => self.free_title(&self.model.title(document)),
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(usual.clone()));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let typing = cx.subscribe_in(
            &input,
            window,
            |screen, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => screen.finish_naming(window, cx),
                InputEvent::Change => {
                    if let Some(naming) = &mut screen.naming {
                        naming.problem = None;
                        cx.notify();
                    }
                }
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        self.naming = Some(Naming {
            what,
            usual,
            before,
            input,
            problem: None,
            _typing: typing,
        });
        cx.notify();
    }

    fn leave_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.naming.take().and_then(|naming| naming.before);
        if let Some(before) = before {
            before.focus(window, cx);
        }
        cx.notify();
    }

    fn finish_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = &mut self.naming else {
            return;
        };
        let typed = naming.input.read(cx).value().trim().to_owned();
        let name = NewName::parse(&typed).ok();
        let wanted = typed.to_lowercase();
        let what = naming.what.clone();
        let is_itself = |path: &DocPath| what == NameFor::Rename(path.clone());
        let is_taken = (self.model.items.iter())
            .any(|item| item.title.to_lowercase() == wanted && !is_itself(&item.path));
        let is_same = matches!(&what, NameFor::Rename(path) if self.model.title(path) == typed);
        match name {
            _ if is_same => self.leave_naming(window, cx),
            _ if typed.is_empty() => naming.problem = Some(Msg::EnvironmentNameEmpty),
            None => naming.problem = Some(Msg::EnvironmentNameInvalid),
            Some(_) if is_taken => naming.problem = Some(Msg::EnvironmentNameTaken),
            Some(name) => {
                self.named = self.naming.take();
                if let Some(before) = self.named.as_ref().and_then(|named| named.before.clone()) {
                    before.focus(window, cx);
                }
                let command = match what {
                    NameFor::New => Command::CreateEnvironment(name),
                    NameFor::Rename(document) => Command::RenameEnvironment { document, name },
                    NameFor::Copy(document) => Command::DuplicateEnvironment { document, name },
                };
                self.outbox.send(command, cx);
            }
        }
        cx.notify();
    }

    pub fn name_is_kept(&mut self) {
        self.named = None;
    }

    pub fn name_is_refused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming.is_some() {
            return;
        }
        self.naming = self.named.take();
        if let Some(naming) = &self.naming {
            naming.input.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    fn ask_import(
        &mut self,
        kind: ImportKind,
        file: Option<std::path::PathBuf>,
        service: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let document = self.model.shown.clone();
        self.outbox.send(
            Command::ReadImport {
                document,
                kind,
                file,
                service,
            },
            cx,
        );
    }

    pub fn sidebar(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let items = self.model.items.len();
        self.side_reach.follow(items, &self.side_scroll, window, cx);
        let tokens = tokens(cx);
        let naming = self.naming.as_ref().map(|naming| {
            let title = |document: &DocPath| self.model.title(document).to_string();
            let (caption, about) = match &naming.what {
                NameFor::New => (None, None),
                NameFor::Rename(document) => {
                    let file = format!("{}.yaml", document.file_stem());
                    (
                        Some(Msg::EnvironmentRenaming {
                            name: title(document),
                        }),
                        Some(Msg::EnvironmentFileStays { file }),
                    )
                }
                NameFor::Copy(document) => (
                    Some(Msg::EnvironmentDuplicating {
                        name: title(document),
                    }),
                    Some(Msg::EnvironmentCopiesSaved),
                ),
            };
            let label = caption
                .as_ref()
                .unwrap_or(&Msg::EnvironmentNewName)
                .text(cx);
            let caption = caption.map(|caption| {
                words(caption.text(cx))
                    .px(px(8.))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
            });
            let about = about.map(|about| {
                rich(&about, cx)
                    .px(px(8.))
                    .text_size(px(12.))
                    .text_color(tokens.muted)
            });
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .on_key_down(cx.listener(|screen, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        screen.leave_naming(window, cx);
                    }
                }))
                .children(caption)
                .child(
                    Field::new("environment-name", label, &naming.input)
                        .wrong(naming.problem.is_some()),
                )
                .children(naming.problem.as_ref().map(|problem| {
                    words(problem.text(cx))
                        .px(px(8.))
                        .text_size(px(12.))
                        .text_color(tokens.red)
                }))
                .children(about.filter(|_| naming.problem.is_none()))
        });
        let start = Button::new("new-environment", Msg::EnvironmentNew.text(cx))
            .icon(Icon::Plus)
            .w_full()
            .on_click(
                cx.listener(|screen, _, window, cx| screen.start_naming(NameFor::New, window, cx)),
            );
        let screen = cx.entity();
        let reach = self.side_reach.clone();
        let list = uniform_list(
            "environments",
            self.model.items.len(),
            move |range: Range<usize>, _, cx| {
                reach.rows(range, cx, |index, cx| {
                    let row =
                        |screen: &mut Self, cx: &mut Context<Self>| screen.side_row(index, cx);
                    Some(screen.update(cx, row))
                })
            },
        )
        .track_scroll(&self.side_scroll)
        .flex_1()
        .min_h_0();
        div()
            .flex()
            .flex_col()
            .h_full()
            .child(match naming {
                Some(naming) => naming.into_any_element(),
                None => start.into_any_element(),
            })
            .children(
                (!self.model.items.is_empty())
                    .then(|| heading(Msg::EnvironmentInWorkspace.text(cx), false, cx)),
            )
            .child(list)
            .into_any_element()
    }

    fn side_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let item = self.model.items[index].clone();
        let is_active = self.model.active.as_ref() == Some(&item.path);
        let is_shown = self.model.shown.as_ref() == Some(&item.path);
        let path = item.path.clone();
        let name = item.title.clone();
        let spoken = if item.needs_a_look {
            Msg::EnvironmentNeedsLook {
                name: name.to_string(),
            }
            .text(cx)
        } else {
            name.clone()
        };
        let of = MenuOf::Environment(item.path.clone());
        let more = self.more_button(("environment-menu", index), &of, name.clone(), false, cx);
        let row = SideRow::new(
            ("environment", index),
            name,
            is_shown,
            cx.listener(move |screen, _, window, cx| {
                if screen.finish_or_stay(window, cx) {
                    screen
                        .outbox
                        .send(Command::ShowEnvironment(path.clone()), cx);
                }
            }),
        )
        .spoken(spoken)
        .leading(
            div()
                .w(px(16.))
                .flex_none()
                .children(is_active.then(|| Icon::Check.sized(16.).text_color(tokens.ink))),
        )
        .trailing(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(7.))
                .mr(px(26.))
                .children(item.needs_a_look.then(|| dot(cx)))
                .child(
                    div()
                        .id(("environment-count", index))
                        .test_support()
                        .child(words(digits(item.variables as u64)))
                        .text_color(tokens.muted)
                        .font_weight(FontWeight::NORMAL),
                ),
        );
        let (by_mouse, by_keys) = (of.clone(), of);
        div()
            .id(("environment-row", index))
            .relative()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |screen, event: &MouseDownEvent, window, cx| {
                    screen.open_menu_at(by_mouse.clone(), event.position, window, cx);
                }),
            )
            .on_key_down(
                cx.listener(move |screen, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "f10" && event.keystroke.modifiers.shift {
                        screen.open_menu(by_keys.clone(), window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .child(row)
            .child(div().absolute().top(px(3.)).right(px(4.)).child(more))
            .into_any_element()
    }

    fn source_actions(
        &self,
        document: &DocPath,
        look: Msg,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 2] {
        let review = Command::ReviewSource(document.clone());
        [
            ("later", Msg::EnvironmentLater, Command::LeaveNotice),
            ("review", look, review),
        ]
        .map(|(id, label, command)| {
            Button::new(id, label.text(cx))
                .on_click(cx.listener(move |screen, _, _, cx| {
                    screen.outbox.send(command.clone(), cx);
                }))
                .into_any_element()
        })
    }

    fn notice(&self, notice: &EnvironmentNotice, cx: &mut Context<Self>) -> Option<AnyElement> {
        let document = self.model.shown.clone()?;
        let name = self.model.title(&document).to_string();
        let button =
            |id: &'static str, label: Msg, cx: &Context<Self>| Button::new(id, label.text(cx));
        let mut actions = Vec::new();
        let (tone, message) = match notice {
            EnvironmentNotice::DraftIsNewer => (Tone::Notice, Msg::EnvironmentDraftNewer { name }),
            EnvironmentNotice::DraftNotKept => {
                (Tone::Notice, Msg::EnvironmentDraftNotKept { name })
            }
            EnvironmentNotice::SourceAsks { key, path } => {
                let command = Command::ConfirmSource {
                    document: document.clone(),
                    key: key.clone(),
                };
                actions.push(
                    button("confirm-source", Msg::EnvironmentReadSource, cx)
                        .on_click(cx.listener(move |screen, _, _, cx| {
                            screen.outbox.send(command.clone(), cx);
                        }))
                        .into_any_element(),
                );
                (
                    Tone::Notice,
                    Msg::EnvironmentSourceAsks {
                        file: format!("{}.yaml", document.file_stem()),
                        path: path.to_string(),
                    },
                )
            }
            EnvironmentNotice::SourceChanged { file, variables } => {
                actions.extend(self.source_actions(&document, Msg::EnvironmentReview, cx));
                (
                    Tone::Notice,
                    Msg::EnvironmentSourceChanged {
                        count: digits(*variables as u64),
                        file: file.to_string(),
                        name,
                    },
                )
            }
            EnvironmentNotice::SourceUnread(file) => {
                actions.extend(self.source_actions(&document, Msg::EnvironmentSourceProblem, cx));
                (
                    Tone::Notice,
                    Msg::EnvironmentSourceUnread {
                        file: file.to_string(),
                        name,
                    },
                )
            }
            EnvironmentNotice::ChangedOutside | EnvironmentNotice::DeletedOutside => {
                let is_deleted = *notice == EnvironmentNotice::DeletedOutside;
                let (keep, take) = (document.clone(), document.clone());
                let instead = if is_deleted {
                    Msg::EnvironmentDropDraft
                } else {
                    Msg::EnvironmentTakeTheirs
                };
                actions.push(
                    button("take-file", instead, cx)
                        .on_click(cx.listener(move |screen, _, _, cx| {
                            screen.outbox.send(Command::TakeFile(take.clone()), cx);
                        }))
                        .into_any_element(),
                );
                actions.push(
                    button("keep-draft", Msg::EnvironmentKeepMine, cx)
                        .on_click(cx.listener(move |screen, _, _, cx| {
                            screen.outbox.send(Command::KeepDraft(keep.clone()), cx);
                        }))
                        .into_any_element(),
                );
                let file = format!("{}.yaml", document.file_stem());
                (
                    Tone::Notice,
                    if is_deleted {
                        Msg::EnvironmentDeletedOutside { file }
                    } else {
                        Msg::EnvironmentConflict { file }
                    },
                )
            }
            EnvironmentNotice::BrokenOutside => (
                Tone::Notice,
                Msg::EnvironmentBrokenDraft {
                    file: format!("{}.yaml", document.file_stem()),
                },
            ),
            EnvironmentNotice::Saved(saved) => (
                Tone::Done,
                match saved {
                    Saved::Plainly => Msg::EnvironmentSavedPlain,
                    Saved::AsTyped => Msg::EnvironmentSavedAsIs,
                    Saved::NotSecret => Msg::EnvironmentSavedNotSecret,
                    Saved::Labelled(names) => match names.as_slice() {
                        [name] => Msg::EnvironmentSavedSecret {
                            name: name.to_string(),
                        },
                        names => Msg::EnvironmentSavedSecrets {
                            count: digits(names.len() as u64),
                        },
                    },
                },
            ),
            EnvironmentNotice::Exported {
                file,
                secrets,
                with_secrets,
            } => {
                let shown = file
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let count = digits(*secrets as u64);
                let file = file.clone();
                actions.push(
                    button("show-export", Msg::CommonShowInFinder, cx)
                        .on_click(move |_, _, cx| cx.reveal_path(&file))
                        .into_any_element(),
                );
                (
                    Tone::Done,
                    match (*secrets, *with_secrets) {
                        (0, _) => Msg::ExportDone { file: shown },
                        (_, false) => Msg::ExportDoneSafe { count, file: shown },
                        (_, true) => Msg::ExportDoneRisky { count, file: shown },
                    },
                )
            }
        };
        Some(banner("environment-notice", tone, &message, actions, cx).into_any_element())
    }

    fn header(&self, document: &DocPath, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let is_active = self.model.active.as_ref() == Some(document);
        let has_draft = self.model.edits > 0;
        let can_save = has_draft || self.has_typed_text(cx);
        let (save, export, used) = (document.clone(), document.clone(), document.clone());
        let first_found = self.model.found.first().cloned();
        let is_broken = self.model.broken.is_some();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .py(px(12.))
            .border_b_1()
            .border_color(tokens.line)
            .child(
                words(self.model.title(document))
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .truncate(),
            )
            .child(if is_active {
                words(Msg::EnvironmentActive.text(cx))
                    .flex_none()
                    .text_color(tokens.muted)
                    .into_any_element()
            } else {
                Button::new("use-environment", Msg::EnvironmentUse.text(cx))
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        screen
                            .outbox
                            .send(Command::UseEnvironment(Some(used.clone())), cx);
                    }))
                    .into_any_element()
            })
            .children(has_draft.then(|| {
                chip(
                    Msg::EnvironmentDraft {
                        count: digits(self.model.edits as u64),
                    }
                    .text(cx),
                    cx,
                )
            }))
            .child(div().flex_1())
            .child(
                Button::new("export", Msg::EnvironmentExport.text(cx))
                    .disabled(is_broken)
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        let command = Command::PrepareExport {
                            document: export.clone(),
                            format: ExportFormat::Dotenv,
                            with_secrets: false,
                        };
                        screen.outbox.send(command, cx);
                    })),
            )
            .child(
                Button::new("import", Msg::EnvironmentImport.text(cx))
                    .primary()
                    .icon(Icon::Download)
                    .disabled(is_broken || self.model.is_read_only())
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        let (kind, file) = match &first_found {
                            Some((kind, file, _)) => (kind.clone(), Some(file.clone())),
                            None => (ImportKind::Dotenv, None),
                        };
                        screen.ask_import(kind, file, None, cx);
                    })),
            )
            .child(
                Button::new("save", Msg::CommonSave.text(cx))
                    .kind(if can_save {
                        ButtonKind::Save
                    } else {
                        ButtonKind::Plain
                    })
                    .disabled(!can_save)
                    .on_click(cx.listener(move |screen, _, window, cx| {
                        if screen.finish_or_stay(window, cx) {
                            screen
                                .outbox
                                .send(Command::SaveEnvironment(save.clone()), cx);
                        }
                    })),
            )
            .into_any_element()
    }

    fn nothing_yet(&self, cx: &mut Context<Self>) -> AnyElement {
        let names: Vec<SharedString> = self
            .model
            .found
            .iter()
            .map(|(_, _, shown)| shown.clone())
            .collect();
        let about = match names.as_slice() {
            [] => Msg::EnvironmentEmptyAbout,
            [file] => Msg::EnvironmentEmptyFound {
                file: file.to_string(),
            },
            [file, other, ..] => Msg::EnvironmentEmptyFoundTwo {
                file: file.to_string(),
                other: other.to_string(),
            },
        };
        let notice = Notice::new(Msg::EnvironmentEmpty.text(cx), about);
        let notice = match self.model.found.first().cloned() {
            Some((kind, file, shown)) => notice.action(
                Button::new(
                    "import-found",
                    Msg::EnvironmentEmptyImport {
                        file: shown.to_string(),
                    }
                    .text(cx),
                )
                .primary()
                .icon(Icon::Download)
                .on_click(cx.listener(move |screen, _, _, cx| {
                    screen.ask_import(kind.clone(), Some(file.clone()), None, cx);
                })),
            ),
            None => notice,
        };
        notice
            .action(
                Button::new("create-by-hand", Msg::EnvironmentCreate.text(cx))
                    .icon(Icon::Plus)
                    .on_click(cx.listener(|screen, _, window, cx| {
                        screen.start_naming(NameFor::New, window, cx)
                    })),
            )
            .into_any_element()
    }

    fn broken(&self, document: &DocPath, broken: BrokenFile, cx: &App) -> AnyElement {
        let file = format!("{}.yaml", document.file_stem());
        let title = match broken {
            BrokenFile::Invalid { line: Some(line) } => Msg::EnvironmentBrokenLine {
                file,
                line: line.to_string(),
            },
            BrokenFile::Invalid { line: None }
            | BrokenFile::NewerFormat(_)
            | BrokenFile::NoPermission
            | BrokenFile::Link
            | BrokenFile::Unreadable => Msg::EnvironmentBrokenFile { file },
        };
        let about = match broken {
            BrokenFile::Invalid { .. } | BrokenFile::Unreadable => Msg::EnvironmentBrokenAbout {
                name: self.model.title(document).to_string(),
            },
            BrokenFile::NewerFormat(format) => Msg::EnvironmentBrokenNewer {
                format: format.get().to_string(),
            },
            BrokenFile::NoPermission => Msg::EnvironmentBrokenAccess,
            BrokenFile::Link => Msg::EnvironmentBrokenLink,
        };
        let about = words(about.text(cx)).mb(px(10.));
        problem("environment-problem", title.text(cx), about, Vec::new(), cx)
            .m(px(16.))
            .into_any_element()
    }

    pub fn main(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match self.model.import.as_ref().map(|import| &import.result) {
            Some(Imported::Rows { rows, .. }) => {
                self.import_reach
                    .follow(rows.len(), &self.import_scroll, window, cx);
            }
            Some(_) => {}
            None => {
                let rows = self.model.rows.len();
                self.reach.follow(rows, &self.scroll, window, cx);
            }
        }
        let frame = div().flex().flex_col().size_full().min_w_0();
        if self.model.is_loading {
            return frame
                .child(
                    words(Msg::CommonLoading.text(cx))
                        .p(px(16.))
                        .text_color(tokens(cx).muted),
                )
                .into_any_element();
        }
        let notice = self
            .model
            .notice
            .clone()
            .and_then(|notice| self.notice(&notice, cx));
        let header = self
            .model
            .shown
            .clone()
            .map(|document| self.header(&document, cx));
        let body = match (&self.model.import, &self.model.shown) {
            (Some(import), _) => {
                let import = import.clone();
                self.import(&import, cx)
            }
            (None, Some(document)) => {
                let document = document.clone();
                match self.model.broken {
                    Some(broken) => self.broken(&document, broken, cx),
                    None => self.table(&document, cx),
                }
            }
            (None, None) => self.nothing_yet(cx),
        };
        let exposed = self.model.exposed.clone();
        let of_a_save = self.model.leak.clone().map(|leak| (leak, LeakOf::Save));
        let leak = of_a_save.or_else(|| {
            let of = |files| LeakOf::Workspace { files };
            exposed.map(|exposed| (exposed.first, of(exposed.files)))
        });
        let leak = leak.map(|(leak, of)| {
            let copy = cx.listener(|screen, command: &String, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(command.clone()));
                screen.has_copied_command = true;
                cx.notify();
            });
            let close = (of != LeakOf::Save).then(|| {
                IconButton::new("leave-exposed", Icon::Close, Msg::CommonDismiss.text(cx)).on_click(
                    cx.listener(|screen, _, _, cx| screen.outbox.send(Command::LeaveExposed, cx)),
                )
            });
            leak_box(&leak, of, self.has_copied_command, copy, close, cx)
        });
        let strays = self.strays(cx);
        let guard = self.guard_modal(cx);
        let export = self.export_modal(cx);
        let deleting = self.delete_modal(cx);
        let menu = self.menu(cx);
        frame
            .children(notice)
            .children(header)
            .children(leak)
            .children(strays)
            .child(body)
            .children(guard)
            .children(export)
            .children(deleting)
            .children(menu)
            .into_any_element()
    }
}
