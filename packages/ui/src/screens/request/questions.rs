use std::collections::HashSet;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div, px,
};
use pirap_application::session::{MovePreview, NewName, TreeKind};
use pirap_components::{
    Button, ButtonKind, Choice, Columns, Dropdown, Field, Modal, ModalFocus, ModalKind, Track,
    code, rich, words,
};
use pirap_domain::{DocPath, VarName};
use pirap_text::Msg;
use pirap_themes::tokens;

use super::RequestScreen;
use super::group::GroupKind;
use super::header_sets::Naming;
use super::model::{ChangedField, GroupChoice, Question, RequestCommand, SaveInto, TreeCommand};
use super::package_question::PackageNeeds;

const CHANGES: Columns<3> = Columns {
    tracks: [Track::Share(140.), Track::Share(190.), Track::Share(190.)],
    padding: 12.,
    gap: 12.,
};
const TALLEST: f32 = 320.;

pub(super) struct Asking {
    pub focus: ModalFocus,
    pub not_secret: HashSet<usize>,
    pub revealed: HashSet<usize>,
    saving: Option<SavingTo>,
    pub naming: Option<Naming>,
    pub needs: PackageNeeds,
}

struct SavingTo {
    name: Entity<InputState>,
    new: Entity<InputState>,
    place: Place,
    name_problem: Option<Msg>,
    new_problem: Option<Msg>,
    _typing: [Subscription; 2],
}

#[derive(Clone)]
enum Place {
    Group(DocPath),
    NewCollection,
    Gone,
}

impl Place {
    fn of(group: Option<DocPath>) -> Self {
        group.map_or(Self::NewCollection, Self::Group)
    }

    fn among(&mut self, groups: &[GroupChoice]) {
        if let Self::Group(chosen) = self
            && !groups.iter().any(|group| group.path == *chosen)
        {
            *self = Self::Gone;
        }
    }

    fn selected(&self) -> Option<Option<DocPath>> {
        match self {
            Self::Group(group) => Some(Some(group.clone())),
            Self::NewCollection => Some(None),
            Self::Gone => None,
        }
    }
}

type Told<'a, T> = (&'a [T], fn(String) -> Msg);

fn what_changes(told: &MovePreview, group: &str) -> Vec<Msg> {
    let listed = |names: &[VarName]| {
        let names: Vec<&str> = names.iter().map(VarName::as_str).collect();
        names.join(", ")
    };
    let mut lines = Vec::new();
    let kept = told.carried.iter().filter(|one| one.from == one.to);
    let kept: Vec<VarName> = kept.map(|one| one.to.clone()).collect();
    if !kept.is_empty() {
        let names = listed(&kept);
        lines.push(Msg::TreeGoesAlong { names });
    }
    for one in told.carried.iter().filter(|one| one.from != one.to) {
        lines.push(Msg::TreeGoesAs {
            from: one.from.as_str().to_owned(),
            to: one.to.as_str().to_owned(),
            group: group.to_owned(),
        });
    }
    let secrets = told.carried.iter().filter(|one| one.is_secret);
    let secrets: Vec<VarName> = secrets.map(|one| one.to.clone()).collect();
    if !secrets.is_empty() {
        let names = listed(&secrets);
        lines.push(Msg::TreeStaysSecret { names });
    }
    type Line = fn(String) -> Msg;
    let named: [(&[VarName], Line); 5] = [
        (&told.with_another_value_there, |names| {
            Msg::TreeAnotherValue { names }
        }),
        (&told.decided_by_the_environment, |names| {
            Msg::TreeByEnvironment { names }
        }),
        (&told.decided_by_another_environment, |names| {
            Msg::TreeByAnotherEnvironment { names }
        }),
        (&told.with_a_value_only_there, |names| Msg::TreeOnlyThere {
            names,
        }),
        (&told.with_an_unsaved_value, |names| Msg::TreeUnsaved {
            names,
        }),
    ];
    for (names, line) in named {
        if !names.is_empty() {
            lines.push(line(listed(names)));
        }
    }
    if told.auth.is_some() {
        lines.push(Msg::TreeAuthChanges);
    }
    let scripts: [Told<'_, DocPath>; 3] = [
        (&told.scripts_that_stop, |count| Msg::TreeScriptsStop {
            count,
        }),
        (&told.scripts_that_start, |count| Msg::TreeScriptsStart {
            count,
        }),
        (&told.scripts_with_computed_names, |count| {
            Msg::TreeScriptsComputed { count }
        }),
    ];
    for (paths, line) in scripts {
        if !paths.is_empty() {
            lines.push(line(paths.len().to_string()));
        }
    }
    lines
}

fn problem_of(typed: &str) -> Msg {
    if typed.trim().is_empty() {
        Msg::EnvironmentNameEmpty
    } else {
        Msg::EnvironmentNameInvalid
    }
}

impl RequestScreen {
    pub(super) fn ask(
        &mut self,
        question: Option<&Question>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model.question.as_ref() == question || self.keeps_the_form(question) {
            return;
        }
        let before = self.asking.take().map(|asking| asking.focus);
        let Some(question) = question else {
            if let Some(focus) = before {
                focus.close(window, cx);
            }
            return;
        };
        let focus = match before {
            Some(focus) => {
                focus.safe().focus(window, cx);
                focus
            }
            None => ModalFocus::open(window, cx),
        };
        let naming = match question {
            Question::HeaderSetName { of, .. } => {
                let name = of.as_ref().map(|of| of.name.clone().into());
                Some(self.start_set_naming(name, window, cx))
            }
            _ => None,
        };
        let saving = match question {
            Question::SaveTo { name, first, .. } => {
                Some(self.start_saving(name.clone(), first.clone(), window, cx))
            }
            Question::Close { .. }
            | Question::Discard { .. }
            | Question::Guard(_)
            | Question::NewHost { .. }
            | Question::Vault { .. }
            | Question::Packages { .. }
            | Question::PageHost { .. }
            | Question::Changes { .. }
            | Question::HeaderSetName { .. }
            | Question::DeleteHeaderSet { .. }
            | Question::DeleteFromTree { .. }
            | Question::TreeAcross { .. } => None,
        };
        self.asking = Some(Asking {
            focus,
            not_secret: HashSet::new(),
            revealed: HashSet::new(),
            saving,
            naming,
            needs: PackageNeeds::new(cx),
        });
    }

    fn keeps_the_form(&mut self, question: Option<&Question>) -> bool {
        let Some(Question::SaveTo { path: asked, .. }) = &self.model.question else {
            return false;
        };
        let Some(Question::SaveTo { path, groups, .. }) = question else {
            return false;
        };
        if asked != path {
            return false;
        }
        let Some(saving) = self
            .asking
            .as_mut()
            .and_then(|asking| asking.saving.as_mut())
        else {
            return false;
        };
        saving.place.among(groups);
        true
    }

    fn start_saving(
        &mut self,
        name: SharedString,
        group: Option<DocPath>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SavingTo {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let new = cx.new(|cx| InputState::new(window, cx));
        name.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let mut follow = |input: &Entity<InputState>| {
            cx.subscribe_in(
                input,
                window,
                |screen, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => screen.finish_saving(window, cx),
                    InputEvent::Change => {
                        if let Some(saving) = screen.saving() {
                            (saving.name_problem, saving.new_problem) = (None, None);
                            cx.notify();
                        }
                    }
                    InputEvent::Focus | InputEvent::Blur => {}
                },
            )
        };
        let typing = [follow(&name), follow(&new)];
        SavingTo {
            name,
            new,
            place: Place::of(group),
            name_problem: None,
            new_problem: None,
            _typing: typing,
        }
    }

    fn saving(&mut self) -> Option<&mut SavingTo> {
        self.asking.as_mut()?.saving.as_mut()
    }

    fn finish_saving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Question::SaveTo { path, groups, .. }) = self.model.question.clone() else {
            return;
        };
        let Some(saving) = self
            .asking
            .as_mut()
            .and_then(|asking| asking.saving.as_mut())
        else {
            return;
        };
        let name = saving.name.read(cx).value().to_string();
        let new = saving.new.read(cx).value().to_string();
        let is_taken = |group: &GroupChoice| {
            group.inside.is_empty() && group.title.to_lowercase() == new.trim().to_lowercase()
        };
        let into = match &saving.place {
            Place::Group(group) => Some(SaveInto::Group(group.clone())),
            Place::Gone => None,
            Place::NewCollection if groups.iter().any(is_taken) => {
                saving.new_problem = Some(Msg::EnvironmentNameTaken);
                None
            }
            Place::NewCollection => match NewName::parse(&new) {
                Ok(new) => Some(SaveInto::NewCollection(new)),
                Err(_) => {
                    saving.new_problem = Some(problem_of(&new));
                    None
                }
            },
        };
        let name = NewName::parse(&name).map_err(|_| problem_of(&name));
        match (name, into) {
            (Ok(name), Some(into)) => {
                self.send(RequestCommand::SaveTo { path, into, name }, cx);
            }
            (Err(problem), _) => {
                saving.name_problem = Some(problem);
                let name = saving.name.clone();
                name.update(cx, |input, cx| input.focus(window, cx));
            }
            (Ok(_), None) if matches!(saving.place, Place::Gone) => {}
            (Ok(_), None) => {
                let new = saving.new.clone();
                new.update(cx, |input, cx| input.focus(window, cx));
            }
        }
        cx.notify();
    }

    pub(super) fn button(
        &self,
        id: &'static str,
        label: Msg,
        command: RequestCommand,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id, label.text(cx)).on_click(cx.listener(move |screen, _, _, cx| {
            screen.send(command.clone(), cx);
        }))
    }

    pub(crate) fn question(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let question = self.model.question.clone()?;
        let asking = self.asking.as_ref()?;
        let focus = &asking.focus;
        Some(match question {
            Question::TreeAcross {
                name,
                group,
                is_copy,
                told,
            } => {
                let (name, group) = (name.to_string(), group.to_string());
                let (title, confirm) = if is_copy {
                    let title = Msg::TreeCopyTitle {
                        name,
                        group: group.clone(),
                    };
                    (title, Msg::MenuDuplicate)
                } else {
                    let title = Msg::TreeMoveTitle {
                        name,
                        group: group.clone(),
                    };
                    (title, Msg::TreeMoveConfirm)
                };
                let confirm_command = RequestCommand::Tree(TreeCommand::ConfirmAcross);
                let lines = what_changes(&told, &group).into_iter();
                Modal::new(
                    "across-question",
                    title.text(cx),
                    ModalKind::Question,
                    focus,
                )
                .children(lines.map(|line| words(line.text(cx))))
                .space()
                .action(self.cancel(focus, cx))
                .action(
                    self.button("confirm-across", confirm, confirm_command, cx)
                        .kind(ButtonKind::Primary),
                )
                .into_any_element()
            }
            Question::DeleteFromTree {
                path,
                name,
                kind,
                has_draft,
            } => {
                let name = name.to_string();
                let (title, about) = match kind {
                    TreeKind::Collection => (
                        Msg::TreeDeleteCollection { name },
                        Msg::TreeDeleteCollectionAbout,
                    ),
                    TreeKind::Folder => {
                        (Msg::TreeDeleteFolder { name }, Msg::TreeDeleteFolderAbout)
                    }
                    TreeKind::Request { .. } if has_draft => {
                        (Msg::TreeDeleteRequest { name }, Msg::TreeDeleteDraftAbout)
                    }
                    TreeKind::Request { .. } => {
                        (Msg::TreeDeleteRequest { name }, Msg::TreeDeleteAbout)
                    }
                };
                let delete = RequestCommand::Tree(TreeCommand::Delete(path));
                Modal::new(
                    "delete-question",
                    title.text(cx),
                    ModalKind::Question,
                    focus,
                )
                .about(words(about.text(cx)))
                .space()
                .action(self.cancel(focus, cx))
                .action(
                    self.button("confirm-delete", Msg::MenuDelete, delete, cx)
                        .kind(ButtonKind::Danger),
                )
                .into_any_element()
            }
            Question::Close { path, name } => {
                let about = match GroupKind::of(&path) {
                    Some(_) => Msg::GroupCloseAbout,
                    None => Msg::RequestCloseAbout,
                };
                let title = Msg::RequestCloseTitle {
                    name: self.name(&name, cx).to_string(),
                };
                let anyway = |keeps_draft| RequestCommand::CloseAnyway {
                    path: path.clone(),
                    keeps_draft,
                };
                Modal::new(
                    "close-tab-question",
                    title.text(cx),
                    ModalKind::Question,
                    focus,
                )
                .about(words(about.text(cx)))
                .action(
                    self.button(
                        "discard-and-close",
                        Msg::RequestDiscardChanges,
                        anyway(false),
                        cx,
                    )
                    .kind(ButtonKind::Danger),
                )
                .space()
                .action(self.cancel(focus, cx))
                .action(self.button("keep-and-close", Msg::RequestKeepDraft, anyway(true), cx))
                .action(
                    self.button(
                        "save-and-close",
                        Msg::CommonSave,
                        RequestCommand::SaveAndClose(path.clone()),
                        cx,
                    )
                    .primary(),
                )
                .into_any_element()
            }
            Question::Discard {
                path,
                name,
                is_unsaved,
            } => {
                let name = self.name(&name, cx).to_string();
                let (title, about, go) = if is_unsaved {
                    (
                        Msg::RequestDiscardTitle { name },
                        Msg::RequestDiscardAbout,
                        Msg::RequestDiscard,
                    )
                } else {
                    (
                        Msg::RequestRestoreTitle { name },
                        Msg::RequestRestoreAbout,
                        Msg::RequestDiscardChanges,
                    )
                };
                Modal::new(
                    "discard-question",
                    title.text(cx),
                    ModalKind::Question,
                    focus,
                )
                .about(words(about.text(cx)))
                .space()
                .action(self.cancel(focus, cx))
                .action(
                    self.button("confirm-discard", go, RequestCommand::Discard(path), cx)
                        .kind(ButtonKind::Danger),
                )
                .into_any_element()
            }
            Question::SaveTo { name, groups, .. } => self.save_to(&name, &groups, asking, cx)?,
            Question::Vault {
                question, asked, ..
            } => self.vault_question(question, &asked, asking, cx),
            Question::Packages {
                question, asked, ..
            } => self.package_question(question, &asked, asking, window, cx),
            Question::NewHost {
                question,
                name,
                leaving,
                ..
            } => self.new_host(question, &name, &leaving, asking, cx),
            Question::PageHost {
                question,
                name,
                counts_in,
                asked,
            } => self.page_question(question, &name, counts_in.as_ref(), &asked, asking, cx),
            Question::Guard(guard) => self.guard(&guard, asking, cx),
            Question::Changes { name, rows } => self.changes(&name, &rows, asking, cx),
            Question::HeaderSetName { of, .. } => self.header_set_name(of, asking, cx)?,
            Question::DeleteHeaderSet { path, set } => {
                self.delete_header_set(path, set, asking, cx)
            }
        })
    }

    pub(super) fn cancel(&self, focus: &ModalFocus, cx: &mut Context<Self>) -> Button {
        self.button(
            "leave-question",
            Msg::CommonCancel,
            RequestCommand::LeaveQuestion,
            cx,
        )
        .safe(focus)
    }

    fn save_to(
        &self,
        name: &SharedString,
        groups: &[GroupChoice],
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let saving = asking.saving.as_ref()?;
        let red = tokens(cx).red;
        let title = Msg::RequestSaveTitle {
            name: self.name(name, cx).to_string(),
        };
        let new = Choice::new(
            None,
            Msg::RequestNewCollection.text(cx),
            Msg::RequestNewCollectionAbout.text(cx),
        );
        let choices: Vec<Choice<Option<DocPath>>> = (groups.iter())
            .map(|group| {
                Choice::new(
                    Some(group.path.clone()),
                    group.title.clone(),
                    group.inside.clone(),
                )
            })
            .chain([new])
            .collect();
        let screen = cx.entity();
        let pick = move |group: &Option<DocPath>, window: &mut Window, cx: &mut gpui_kit::App| {
            screen.update(cx, |screen, cx| {
                if let Some(saving) = screen.saving() {
                    saving.place = Place::of(group.clone());
                    if group.is_none() {
                        let new = saving.new.clone();
                        new.update(cx, |new, cx| new.focus(window, cx));
                    }
                    cx.notify();
                }
            });
        };
        let label = |text: Msg, cx: &Context<Self>| {
            words(text.text(cx))
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
        };
        let trouble = |problem: &Option<Msg>, cx: &Context<Self>| {
            let problem = problem.as_ref().map(|problem| problem.text(cx));
            problem.map(|problem| words(problem).text_size(px(12.)).text_color(red))
        };
        let selected = saving.place.selected();
        let gone = matches!(saving.place, Place::Gone).then_some(Msg::RequestSaveGone);
        let form = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .mb(px(16.))
            .child(label(Msg::RequestName, cx))
            .child(
                Field::new("request-name", Msg::RequestName.text(cx), &saving.name)
                    .wrong(saving.name_problem.is_some()),
            )
            .children(trouble(&saving.name_problem, cx))
            .child(label(Msg::RequestSaveWhere, cx).mt(px(6.)))
            .child(Dropdown::new(
                "save-where",
                Msg::RequestSaveWhere.text(cx),
                choices,
                selected.as_ref(),
                pick,
            ))
            .children(trouble(&gone, cx))
            .children(matches!(saving.place, Place::NewCollection).then(|| {
                Field::new(
                    "new-collection",
                    Msg::RequestCollectionName.text(cx),
                    &saving.new,
                )
                .wrong(saving.new_problem.is_some())
            }))
            .children(trouble(&saving.new_problem, cx));
        let modal = Modal::new("save-to", title.text(cx), ModalKind::Form, &asking.focus)
            .child(form)
            .space()
            .action(self.cancel(&asking.focus, cx))
            .action(
                Button::new("save-here", Msg::CommonSave.text(cx))
                    .primary()
                    .on_click(
                        cx.listener(|screen, _, window, cx| screen.finish_saving(window, cx)),
                    ),
            );
        Some(modal.into_any_element())
    }

    fn changes(
        &self,
        name: &SharedString,
        rows: &[ChangedField],
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let title = Msg::RequestChangesTitle {
            name: self.name(name, cx).to_string(),
        };
        let labels = [
            Msg::RequestChangesField,
            Msg::RequestChangesFrom,
            Msg::RequestChangesTo,
        ]
        .map(|label| label.text(cx));
        let drawn = rows.iter().enumerate().map(|(index, row)| {
            let texts = [&row.field, &row.from, &row.to];
            let cells = texts
                .into_iter()
                .enumerate()
                .map(|(column, text)| CHANGES.cell(column).child(code(text.clone()).w_full()));
            CHANGES
                .row()
                .id(("changed-field", index))
                .items_start()
                .py(px(7.))
                .when(index > 0, |row| row.border_t_1().border_color(tokens.line))
                .children(cells)
        });
        let table = div()
            .flex()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(tokens.line)
            .overflow_hidden()
            .child(CHANGES.header(labels, 30., cx))
            .child(
                div()
                    .id("changes")
                    .max_h(px(TALLEST))
                    .overflow_y_scroll()
                    .children(drawn),
            );
        Modal::new(
            "changes-modal",
            title.text(cx),
            ModalKind::Form,
            &asking.focus,
        )
        .wide()
        .about(rich(&Msg::RequestChangesAbout, cx))
        .child(div().mb(px(14.)).child(if rows.is_empty() {
            words(Msg::RequestChangesNone.text(cx)).into_any_element()
        } else {
            table.into_any_element()
        }))
        .space()
        .action(
            self.button(
                "leave-question",
                Msg::CommonClose,
                RequestCommand::LeaveQuestion,
                cx,
            )
            .safe(&asking.focus),
        )
        .into_any_element()
    }
}
