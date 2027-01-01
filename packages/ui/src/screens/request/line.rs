use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, SharedString, Window, div, px};
use pirap_components::{Choice, Dropdown, Press, VariableField, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::RequestScreen;
use super::editor::Editor;
use super::model::{Page, Question, RequestChange, RequestCommand, StoppedBy};

const SEND_WIDTH: f32 = 92.;
const LETTER_WIDTH: f32 = 8.4;
const METHODS: [(&str, Msg); 7] = [
    ("GET", Msg::RequestMethodGet),
    ("POST", Msg::RequestMethodPost),
    ("PUT", Msg::RequestMethodPut),
    ("PATCH", Msg::RequestMethodPatch),
    ("DELETE", Msg::RequestMethodDelete),
    ("HEAD", Msg::RequestMethodHead),
    ("OPTIONS", Msg::RequestMethodOptions),
];

pub(super) fn method_choices(written: &str, cx: &App) -> Vec<Choice<String>> {
    let choice = |name: &str, about: SharedString| {
        let choice = Choice::new(name.to_owned(), name.to_owned(), about);
        choice.in_code().shown_closed_as(name.to_owned())
    };
    let known = METHODS.iter();
    let own = (known.clone().all(|(name, _)| *name != written))
        .then(|| choice(written, SharedString::default()));
    known
        .map(|(name, about)| choice(name, about.text(cx)))
        .chain(own)
        .collect()
}

impl RequestScreen {
    pub fn is_sending(&self) -> bool {
        let page = self.model.page.as_ref();
        page.is_some_and(|page| page.reply.is_sending())
    }

    pub fn send_now(&self, cx: &mut Context<Self>) {
        let page = self.model.page.as_ref();
        if let Some(page) = page.filter(|page| {
            page.group.is_none() && page.broken.is_none() && !page.reply.is_sending()
        }) {
            self.send(RequestCommand::Send(page.item.path.clone()), cx);
        }
    }

    pub fn is_asking_for_a_send(&self) -> bool {
        self.asking_send().is_some()
    }

    fn asking_send(&self) -> Option<&DocPath> {
        match &self.model.question {
            Some(
                Question::NewHost { path, .. }
                | Question::Vault { path, .. }
                | Question::Packages { path, .. },
            ) => Some(path),
            _ => None,
        }
    }

    pub fn stop_now(&self, by: StoppedBy, cx: &mut Context<Self>) {
        if let Some(path) = self.asking_send() {
            self.send(
                RequestCommand::StopAsking {
                    path: path.clone(),
                    by,
                },
                cx,
            );
            return;
        }
        let page = self.model.page.as_ref();
        if let Some(page) = page.filter(|page| page.reply.is_sending()) {
            self.send(
                RequestCommand::Stop {
                    path: page.item.path.clone(),
                    by,
                },
                cx,
            );
        }
    }

    fn send_button(&self, page: &Page, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let is_sending = page.reply.is_sending();
        let (label, icon) = if is_sending {
            (Msg::RequestStop, Icon::Stop)
        } else {
            (Msg::RequestSend, Icon::Send)
        };
        let ink = if is_sending {
            tokens.red
        } else {
            tokens.on_accent
        };
        let edge = if is_sending {
            tokens.red
        } else {
            tokens.accent
        };
        Press::new("send", label.text(cx))
            .radius(8.)
            .flex_none()
            .min_w(px(SEND_WIDTH))
            .h(px(32.))
            .px(px(14.))
            .gap(px(8.))
            .justify_center()
            .border_1()
            .border_color(edge)
            .bg(if is_sending {
                tokens.panel
            } else {
                tokens.accent
            })
            .text_color(ink)
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(cx.listener(|screen, _, _, cx| {
                if screen.is_sending() {
                    screen.stop_now(StoppedBy::TheButton, cx);
                } else {
                    screen.send_now(cx);
                }
            }))
            .child(icon.sized(15.).text_color(ink))
            .child(words(label.text(cx)))
            .into_any_element()
    }

    pub(super) fn url_line(
        &self,
        page: &Page,
        editor: &Editor,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let written = page.request.method.clone();
        let methods = method_choices(&written, cx);
        let screen = cx.entity();
        let method = Dropdown::new(
            "method",
            Msg::RequestMethod.text(cx),
            methods,
            Some(&written),
            move |picked: &String, _: &mut Window, cx: &mut App| {
                screen.update(cx, |screen, cx| {
                    screen.change(RequestChange::Method(picked.clone()), cx);
                });
            },
        )
        .compact()
        .ink(super::method::ink(&written, cx));
        let letters = written.chars().count().clamp(3, 10) as f32;
        let method_width = px(38. + letters * LETTER_WIDTH);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .mx(px(16.))
            .mb(px(12.))
            .p(px(5.))
            .pl(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.sunk)
            .child(div().flex_none().w(method_width).child(method))
            .child(
                div().flex_1().min_w_0().child(
                    VariableField::new("url", Msg::RequestUrl.text(cx), &editor.address)
                        .hint(Msg::RequestUrlHint.text(cx))
                        .names(&editor.names)
                        .text_size(14.)
                        .bare(),
                ),
            )
            .child(self.send_button(page, cx))
            .into_any_element()
    }
}
