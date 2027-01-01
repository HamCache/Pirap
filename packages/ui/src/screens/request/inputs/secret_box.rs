use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Entity, Focusable as _, Role, SharedString, Subscription,
    Task, Window,
};
use gpui_kit::{div, px};
use pirap_application::session::FieldState;
use pirap_components::{
    IconButton, KnownNames, Press, VariableEvent, VariableField, VariableText, code, words,
};
use pirap_domain::{SecretSlot, SecretValue};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::screens::request::RequestScreen;
use crate::screens::request::model::{Page, RequestChange, RequestCommand, SecretCommand};

const COPIED_FOR: Duration = Duration::from_secs(2);
const DOTS: &str = "••••••••••••";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Openness {
    Closed,
    WhileTyping,
    UntilClosed,
}

struct SecretBox {
    text: Entity<VariableText>,
    said: SharedString,
    openness: Openness,
    was_open_when_pressed: bool,
    _typing: Subscription,
}

#[derive(Clone, Default)]
pub(crate) struct Visit(Rc<()>);

impl PartialEq for Visit {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Default)]
pub(in crate::screens::request) struct Secrets {
    visit: Visit,
    boxes: HashMap<SecretSlot, SecretBox>,
    copied: Option<(SecretSlot, bool)>,
    fading: Option<Task<()>>,
}

fn state_of<'a>(page: &'a Page, slot: &SecretSlot) -> &'a FieldState {
    let field = page.secrets.iter().find(|field| field.slot == *slot);
    field.map_or(&FieldState::Empty, |field| &field.state)
}

fn said_openly(page: &Page, slot: &SecretSlot) -> SharedString {
    match state_of(page, slot) {
        FieldState::FilledByAVariable(text) => text.clone().into(),
        FieldState::OnThisComputer | FieldState::Empty => SharedString::default(),
    }
}

impl SecretBox {
    fn new(
        slot: &SecretSlot,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let said = said_openly(page, slot);
        let text = cx.new(|cx| VariableText::new(said.clone(), window, cx));
        let slot = slot.clone();
        let typing =
            cx.subscribe_in(
                &text,
                window,
                move |screen, text, event, window, cx| match event {
                    VariableEvent::Changed => {
                        let typed = text.read(cx).text(cx);
                        let Some(secret) = screen.secret_box(&slot) else {
                            return;
                        };
                        secret.said = typed.clone();
                        if secret.openness == Openness::Closed {
                            secret.openness = Openness::WhileTyping;
                        }
                        let change = RequestChange::Secret {
                            slot: slot.clone(),
                            value: SecretValue::new(typed.to_string()),
                        };
                        screen.change(change, cx);
                    }
                    VariableEvent::Blurred => {
                        let page = screen.model.page.clone();
                        let secret = screen.secret_box(&slot);
                        if let (Some(secret), Some(page)) = (secret, page)
                            && secret.openness == Openness::WhileTyping
                        {
                            secret.close(&slot, &page, window, cx);
                            cx.notify();
                        }
                    }
                    VariableEvent::EnterPressed { with_command: true } => screen.send_now(cx),
                    _ => {}
                },
            );
        Self {
            text,
            said,
            openness: Openness::Closed,
            was_open_when_pressed: false,
            _typing: typing,
        }
    }

    fn say(&mut self, said: SharedString, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.said = said.clone();
        self.text
            .update(cx, |text, cx| text.set_text(said, window, cx));
    }

    fn close(
        &mut self,
        slot: &SecretSlot,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) {
        self.openness = Openness::Closed;
        self.say(said_openly(page, slot), window, cx);
    }
}

impl Secrets {
    pub fn follow(
        &mut self,
        before: Option<&Page>,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) {
        let had_a_draft = before.is_some_and(|before| before.item.draft.is_some());
        let has_lost_its_draft = had_a_draft && page.item.draft.is_none();
        for (slot, secret) in &mut self.boxes {
            let is_typed_in = secret.text.focus_handle(cx).is_focused(window);
            let is_replaced = has_lost_its_draft && !is_typed_in;
            let is_hidden = *state_of(page, slot) == FieldState::OnThisComputer;
            let is_open = secret.openness != Openness::Closed;
            if !is_hidden || !is_open || is_replaced {
                let openly = said_openly(page, slot);
                let is_being_spaced = is_typed_in && secret.said.trim() == openly.as_ref();
                if secret.said != openly && !is_being_spaced {
                    secret.say(openly, window, cx);
                }
                if !is_hidden && secret.openness == Openness::UntilClosed || is_replaced {
                    secret.openness = Openness::Closed;
                }
            }
        }
    }

    pub fn close_all(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.visit = Visit::default();
        for (slot, secret) in &mut self.boxes {
            secret.close(slot, page, window, cx);
        }
    }

    pub fn field(
        &mut self,
        label: &SharedString,
        slot: &SecretSlot,
        page: &Page,
        names: &KnownNames,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let secret = self
            .boxes
            .entry(slot.clone())
            .or_insert_with(|| SecretBox::new(slot, page, window, cx));
        let id = SharedString::from(slot.as_str().to_owned());
        let is_hidden = *state_of(page, slot) == FieldState::OnThisComputer;
        let is_closed = is_hidden && secret.openness == Openness::Closed;
        let reveal = |is_to_type| {
            RequestCommand::Secret(SecretCommand::Reveal {
                path: page.item.path.clone(),
                slot: slot.clone(),
                is_to_type,
            })
        };
        let field = if is_closed {
            let (tokens, command) = (tokens(cx), reveal(true));
            Press::new(id.clone(), label.clone())
                .radius(8.)
                .flex_1()
                .min_w_0()
                .justify_start()
                .min_h(px(32.))
                .px(px(10.))
                .border_1()
                .border_color(tokens.line)
                .bg(tokens.panel)
                .on_click(cx.listener(move |screen, _, _, cx| screen.send(command.clone(), cx)))
                .child(code(DOTS).min_w_0().overflow_hidden().whitespace_nowrap())
                .into_any_element()
        } else {
            let field = VariableField::new(id.clone(), label.clone(), &secret.text).names(names);
            div().flex_1().min_w_0().child(field).into_any_element()
        };
        let line = div()
            .flex()
            .flex_1()
            .items_center()
            .min_w_0()
            .gap(px(4.))
            .child(field);
        if !is_hidden {
            return line.into_any_element();
        }
        let name = label.to_string();
        let eye = if is_closed {
            let (slot, command) = (slot.clone(), reveal(false));
            let label = Msg::EnvironmentShow { name: name.clone() };
            IconButton::new(
                SharedString::from(format!("show-{id}")),
                Icon::Eye,
                label.text(cx),
            )
            .on_click(cx.listener(move |screen, click: &ClickEvent, _, cx| {
                let is_by_mouse = matches!(click, ClickEvent::Mouse(_));
                if !is_by_mouse || !screen.has_just_hidden(&slot) {
                    screen.send(command.clone(), cx);
                }
            }))
        } else {
            let (slot, label) = (
                slot.clone(),
                Msg::EnvironmentHide { name: name.clone() }.text(cx),
            );
            IconButton::new(
                SharedString::from(format!("show-{id}")),
                Icon::EyeOff,
                label,
            )
            .on(true)
            .on_click(cx.listener(move |screen, _, window, cx| {
                screen.hide_secret(&slot, window, cx);
            }))
        };
        let pressed = slot.clone();
        let eye = div()
            .flex_none()
            .capture_any_mouse_down(cx.listener(move |screen, _, _, _| {
                if let Some(secret) = screen.secret_box(&pressed) {
                    secret.was_open_when_pressed = secret.openness != Openness::Closed;
                }
            }))
            .child(eye);
        let copied = self.copied.as_ref().filter(|(copied, _)| copied == slot);
        let copied = copied.map(|(_, is_done)| *is_done);
        let command = RequestCommand::Secret(SecretCommand::Copy {
            path: page.item.path.clone(),
            slot: slot.clone(),
        });
        let icon = if copied == Some(true) {
            Icon::Check
        } else {
            Icon::Copy
        };
        let copy = IconButton::new(
            SharedString::from(format!("copy-{id}")),
            icon,
            Msg::EnvironmentCopy { name }.text(cx),
        )
        .on(copied == Some(true))
        .on_click(cx.listener(move |screen, _, _, cx| screen.send(command.clone(), cx)));
        let said = copied.map(|is_done| {
            let message = if is_done {
                Msg::CommonCopied
            } else {
                Msg::CommonCopyFailed
            };
            div()
                .id(SharedString::from(format!("copied-{id}")))
                .role(Role::Status)
                .flex_none()
                .child(words(message.text(cx)).text_color(tokens(cx).muted))
        });
        line.children(said)
            .child(eye)
            .child(copy)
            .into_any_element()
    }
}

impl RequestScreen {
    fn secret_box(&mut self, slot: &SecretSlot) -> Option<&mut SecretBox> {
        self.editor.as_mut()?.secrets.boxes.get_mut(slot)
    }

    pub(crate) fn visit_of_the_secrets(&self) -> Option<Visit> {
        self.editor
            .as_ref()
            .map(|editor| editor.secrets.visit.clone())
    }

    fn has_just_hidden(&mut self, slot: &SecretSlot) -> bool {
        self.secret_box(slot)
            .is_some_and(|secret| std::mem::take(&mut secret.was_open_when_pressed))
    }

    fn hide_secret(&mut self, slot: &SecretSlot, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.model.page.clone();
        if let (Some(secret), Some(page)) = (self.secret_box(slot), page) {
            secret.close(slot, &page, window, cx);
            cx.notify();
        }
    }

    pub(crate) fn show_secret(
        &mut self,
        slot: &SecretSlot,
        value: &SecretValue,
        is_to_type: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(secret) = self.secret_box(slot) else {
            return;
        };
        secret.openness = if is_to_type {
            Openness::WhileTyping
        } else {
            Openness::UntilClosed
        };
        secret.say(value.expose().to_owned().into(), window, cx);
        if is_to_type {
            secret.text.update(cx, |text, cx| text.focus(window, cx));
        }
        cx.notify();
    }

    pub(crate) fn secret_copied(
        &mut self,
        slot: SecretSlot,
        is_done: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        editor.secrets.copied = Some((slot, is_done));
        editor.secrets.fading = Some(cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = screen.update(cx, |screen, cx| {
                if let Some(editor) = &mut screen.editor {
                    editor.secrets.copied = None;
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}
