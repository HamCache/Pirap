use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Entity, SharedString, Subscription, Window, div, px};
use pirap_components::{Button, ButtonKind, Field, Modal, ModalKind, words};
use pirap_domain::DocPath;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::RequestScreen;
use super::model::{HeaderSetChange, Question, RequestCommand};
use super::questions::Asking;

pub(super) struct Naming {
    name: Entity<InputState>,
    problem: Option<Msg>,
    _typing: Subscription,
}

impl RequestScreen {
    pub(super) fn start_set_naming(
        &mut self,
        of: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Naming {
        let now = of.unwrap_or_default();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(now));
        name.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let typing = cx.subscribe_in(
            &name,
            window,
            |screen, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => screen.finish_set_naming(window, cx),
                InputEvent::Change => {
                    if let Some(naming) = screen.set_naming() {
                        naming.problem = None;
                        cx.notify();
                    }
                }
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        Naming {
            name,
            problem: None,
            _typing: typing,
        }
    }

    fn set_naming(&mut self) -> Option<&mut Naming> {
        self.asking.as_mut()?.naming.as_mut()
    }

    fn finish_set_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Question::HeaderSetName { path, of }) = self.model.question.clone() else {
            return;
        };
        let page = self.model.page.as_ref();
        let sets = page.map(|page| page.around.header_sets.clone());
        let sets = sets.unwrap_or_default();
        let Some(naming) = self.set_naming() else {
            return;
        };
        let name = naming.name.clone();
        let typed = name.read(cx).value().trim().to_owned();
        let is_its_own = |other: &str| of.as_ref().is_some_and(|of| of.as_ref() == other);
        let is_taken = (sets.iter()).any(|set| set.name.trim() == typed && !is_its_own(&set.name));
        let problem = if typed.is_empty() {
            Some(Msg::ToastHeaderSetNameEmpty)
        } else if is_taken {
            Some(Msg::ToastHeaderSetNameTaken)
        } else {
            None
        };
        if let Some(naming) = self.set_naming() {
            naming.problem.clone_from(&problem);
        }
        if problem.is_some() {
            name.update(cx, |input, cx| input.focus(window, cx));
        } else {
            let change = match of {
                Some(from) => HeaderSetChange::Rename {
                    from: from.to_string(),
                    to: typed,
                },
                None => HeaderSetChange::Add(typed),
            };
            self.send(RequestCommand::ChangeHeaderSets { path, change }, cx);
        }
        cx.notify();
    }

    pub(super) fn header_set_name(
        &self,
        of: Option<SharedString>,
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let naming = asking.naming.as_ref()?;
        let title = match of {
            Some(of) => Msg::HeadersSetRenameTitle {
                name: of.to_string(),
            },
            None => Msg::HeadersSetNameTitle,
        };
        let red = tokens(cx).red;
        let problem = naming.problem.as_ref().map(|problem| problem.text(cx));
        let form = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .mb(px(16.))
            .child(words(Msg::HeadersSetName.text(cx)).text_size(px(12.5)))
            .child(
                Field::new(
                    "header-set-name",
                    Msg::HeadersSetName.text(cx),
                    &naming.name,
                )
                .wrong(problem.is_some()),
            )
            .children(problem.map(|problem| words(problem).text_size(px(12.)).text_color(red)));
        let modal = Modal::new(
            "name-header-set",
            title.text(cx),
            ModalKind::Form,
            &asking.focus,
        )
        .child(form)
        .space()
        .action(self.cancel(&asking.focus, cx))
        .action(
            Button::new("save-header-set", Msg::CommonSave.text(cx))
                .primary()
                .on_click(
                    cx.listener(|screen, _, window, cx| screen.finish_set_naming(window, cx)),
                ),
        );
        Some(modal.into_any_element())
    }

    pub(super) fn delete_header_set(
        &self,
        path: DocPath,
        name: &SharedString,
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = Msg::HeadersSetDeleteTitle {
            name: name.to_string(),
        };
        let delete = RequestCommand::ChangeHeaderSets {
            path,
            change: HeaderSetChange::Delete(name.to_string()),
        };
        Modal::new(
            "delete-header-set-question",
            title.text(cx),
            ModalKind::Question,
            &asking.focus,
        )
        .about(words(Msg::HeadersSetDeleteAbout.text(cx)))
        .space()
        .action(
            self.button(
                "keep-header-set",
                Msg::CommonCancel,
                RequestCommand::LeaveQuestion,
                cx,
            )
            .safe(&asking.focus),
        )
        .action(
            self.button(
                "confirm-delete-header-set",
                Msg::HeadersSetDelete,
                delete,
                cx,
            )
            .kind(ButtonKind::Danger),
        )
        .into_any_element()
    }
}
