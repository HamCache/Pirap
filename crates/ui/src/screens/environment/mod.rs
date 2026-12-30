mod export;
mod guard;
mod import;
mod table;

use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, KeyDownEvent, SharedString, Subscription, Task,
    UniformListScrollHandle, Window, div, px,
};
use pirap_domain::{DocPath, FileStem, ImportKind, VarName};

use crate::icons::Icon;
use crate::model::{
    Command, EnvironmentModel, EnvironmentNotice, Outbox, Saved, Shown, document_name,
};
use crate::parts::{
    Button, ButtonKind, Field, ModalFocus, Notice, SideRow, Tone, banner, chip, dot, heading, words,
};
use crate::text::{Msg, digits};
use crate::theme::tokens;

const COPIED_FOR: Duration = Duration::from_secs(2);

struct Naming {
    input: Entity<InputState>,
    problem: Option<Msg>,
    _typing: Subscription,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Cell {
    Name(VarName),
    Value(VarName),
    New,
}

struct Editing {
    document: DocPath,
    cell: Cell,
    name: Entity<InputState>,
    value: Entity<InputState>,
    is_wrong: bool,
    _typing: [Subscription; 2],
}

struct Asking {
    focus: ModalFocus,
    not_secret: HashSet<VarName>,
    revealed: HashSet<VarName>,
}

pub struct EnvironmentScreen {
    pub model: EnvironmentModel,
    outbox: Outbox,
    naming: Option<Naming>,
    editing: Option<Editing>,
    guard: Option<Asking>,
    export: Option<ModalFocus>,
    copied: Option<(VarName, bool)>,
    copied_until: Option<Task<()>>,
    scroll: UniformListScrollHandle,
}

impl EnvironmentScreen {
    pub fn new(outbox: Outbox) -> Self {
        Self {
            model: EnvironmentModel::default(),
            outbox,
            naming: None,
            editing: None,
            guard: None,
            export: None,
            copied: None,
            copied_until: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn set(&mut self, model: EnvironmentModel, window: &mut Window, cx: &mut Context<Self>) {
        match (&model.guard, self.guard.is_some()) {
            (Some(_), false) => {
                self.guard = Some(Asking {
                    focus: ModalFocus::open(window, cx),
                    not_secret: HashSet::new(),
                    revealed: HashSet::new(),
                });
            }
            (None, true) => {
                if let Some(asking) = self.guard.take() {
                    asking.focus.close(window, cx);
                }
            }
            (Some(_), true) | (None, false) => {}
        }
        match (&model.export, self.export.is_some()) {
            (Some(_), false) => self.export = Some(ModalFocus::open(window, cx)),
            (None, true) => {
                if let Some(focus) = self.export.take() {
                    focus.close(window, cx);
                }
            }
            (Some(_), true) | (None, false) => {}
        }
        if self.model.shown != model.shown {
            self.editing = None;
            self.scroll = UniformListScrollHandle::new();
        }
        self.model = model;
        cx.notify();
    }

    pub fn has_modal(&self) -> bool {
        self.guard.is_some() || self.export.is_some()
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
        for row in &mut self.model.rows {
            if matches!(row.value, Shown::Revealed(_)) {
                row.value = Shown::Hidden;
            }
        }
        cx.notify();
    }

    fn start_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |input, cx| input.focus(window, cx));
        let typing = cx.subscribe(&input, |screen, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => screen.finish_naming(cx),
            InputEvent::Change => {
                if let Some(naming) = &mut screen.naming {
                    naming.problem = None;
                    cx.notify();
                }
            }
            InputEvent::Focus | InputEvent::Blur => {}
        });
        self.naming = Some(Naming {
            input,
            problem: None,
            _typing: typing,
        });
        cx.notify();
    }

    fn finish_naming(&mut self, cx: &mut Context<Self>) {
        let Some(naming) = &mut self.naming else {
            return;
        };
        let typed = naming.input.read(cx).value().trim().to_owned();
        let stem = FileStem::parse(&typed).ok();
        let is_taken = stem.as_ref().is_some_and(|stem| {
            self.model.items.iter().any(|item| {
                FileStem::parse(item.path.file_stem())
                    .is_ok_and(|used| used.clash_key() == stem.clash_key())
            })
        });
        match stem {
            _ if typed.is_empty() => naming.problem = Some(Msg::EnvironmentNameEmpty),
            None => naming.problem = Some(Msg::EnvironmentNameInvalid),
            Some(_) if is_taken => naming.problem = Some(Msg::EnvironmentNameTaken),
            Some(stem) => {
                self.naming = None;
                self.outbox.send(Command::CreateEnvironment(stem), cx);
            }
        }
        cx.notify();
    }

    fn ask_import(
        &mut self,
        kind: ImportKind,
        file: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let document = self.model.shown.clone();
        self.outbox.send(
            Command::ReadImport {
                document,
                kind,
                file,
            },
            cx,
        );
    }

    pub fn sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let naming = self.naming.as_ref().map(|naming| {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .on_key_down(cx.listener(|screen, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        screen.naming = None;
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .child(
                    Field::new(
                        "environment-name",
                        Msg::EnvironmentNewName.text(cx),
                        &naming.input,
                    )
                    .wrong(naming.problem.is_some()),
                )
                .children(naming.problem.as_ref().map(|problem| {
                    words(problem.text(cx))
                        .px(px(8.))
                        .text_size(px(12.))
                        .text_color(tokens.red)
                }))
        });
        let start = Button::new("new-environment", Msg::EnvironmentNew.text(cx))
            .icon(Icon::Plus)
            .w_full()
            .on_click(cx.listener(|screen, _, window, cx| screen.start_naming(window, cx)));
        let items = self.model.items.clone();
        let rows = items.into_iter().enumerate().map(|(index, item)| {
            let is_active = self.model.active.as_ref() == Some(&item.path);
            let is_shown = self.model.shown.as_ref() == Some(&item.path);
            let path = item.path.clone();
            let name = document_name(&item.path);
            let spoken = if item.needs_a_look {
                Msg::EnvironmentNeedsLook {
                    name: name.to_string(),
                }
                .text(cx)
            } else {
                name.clone()
            };
            SideRow::new(
                ("environment", index),
                name,
                is_shown,
                cx.listener(move |screen, _, _, cx| {
                    screen
                        .outbox
                        .send(Command::ShowEnvironment(path.clone()), cx);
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
                    .children(item.needs_a_look.then(|| dot(cx)))
                    .child(
                        words(digits(item.variables as u64))
                            .text_color(tokens.muted)
                            .font_weight(FontWeight::NORMAL),
                    ),
            )
        });
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .child(match naming {
                Some(naming) => naming.into_any_element(),
                None => start.into_any_element(),
            })
            .child(heading(Msg::EnvironmentInWorkspace.text(cx), false, cx))
            .children(rows)
            .into_any_element()
    }

    fn notice(&self, notice: &EnvironmentNotice, cx: &mut Context<Self>) -> Option<AnyElement> {
        let document = self.model.shown.clone()?;
        let name = document_name(&document).to_string();
        let button =
            |id: &'static str, label: Msg, cx: &Context<Self>| Button::new(id, label.text(cx));
        let mut actions = Vec::new();
        let (tone, message) = match notice {
            EnvironmentNotice::SourceChanged { file, variables } => {
                actions.push(
                    button("later", Msg::EnvironmentLater, cx)
                        .on_click(cx.listener(|screen, _, _, cx| {
                            screen.outbox.send(Command::LeaveNotice, cx);
                        }))
                        .into_any_element(),
                );
                let review = document.clone();
                actions.push(
                    button("review", Msg::EnvironmentReview, cx)
                        .on_click(cx.listener(move |screen, _, _, cx| {
                            screen
                                .outbox
                                .send(Command::ReviewSource(review.clone()), cx);
                        }))
                        .into_any_element(),
                );
                (
                    Tone::Notice,
                    Msg::EnvironmentSourceChanged {
                        count: digits(*variables as u64),
                        file: file.to_string(),
                        name,
                    },
                )
            }
            EnvironmentNotice::ChangedOutside => {
                let (keep, take) = (document.clone(), document.clone());
                actions.push(
                    button("take-file", Msg::EnvironmentTakeTheirs, cx)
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
                (
                    Tone::Notice,
                    Msg::EnvironmentConflict {
                        file: format!("{name}.yaml"),
                    },
                )
            }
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
        let (save, export, used) = (document.clone(), document.clone(), document.clone());
        let first_found = self.model.found.first().cloned();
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
                words(document_name(document))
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
                Button::new("export", Msg::EnvironmentExport.text(cx)).on_click(cx.listener(
                    move |screen, _, _, cx| {
                        screen
                            .outbox
                            .send(Command::PrepareExport(export.clone()), cx);
                    },
                )),
            )
            .child(
                Button::new("import", Msg::EnvironmentImport.text(cx))
                    .primary()
                    .icon(Icon::Download)
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        let (kind, file) = match &first_found {
                            Some((kind, file, _)) => (kind.clone(), Some(file.clone())),
                            None => (ImportKind::Dotenv, None),
                        };
                        screen.ask_import(kind, file, cx);
                    })),
            )
            .child(
                Button::new("save", Msg::CommonSave.text(cx))
                    .kind(if has_draft {
                        ButtonKind::Save
                    } else {
                        ButtonKind::Plain
                    })
                    .disabled(!has_draft)
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        screen
                            .outbox
                            .send(Command::SaveEnvironment(save.clone()), cx);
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
                    screen.ask_import(kind.clone(), Some(file.clone()), cx);
                })),
            ),
            None => notice,
        };
        notice
            .action(
                Button::new("create-by-hand", Msg::EnvironmentCreate.text(cx))
                    .icon(Icon::Plus)
                    .on_click(cx.listener(|screen, _, window, cx| screen.start_naming(window, cx))),
            )
            .into_any_element()
    }

    pub fn main(&mut self, cx: &mut Context<Self>) -> AnyElement {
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
                self.table(&document, cx)
            }
            (None, None) => self.nothing_yet(cx),
        };
        let guard = self.guard_modal(cx);
        let export = self.export_modal(cx);
        frame
            .children(notice)
            .children(header)
            .child(body)
            .children(guard)
            .children(export)
            .into_any_element()
    }
}
