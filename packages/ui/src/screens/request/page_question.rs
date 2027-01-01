use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, FontWeight, SharedString, div, px};
use pirap_application::ports::PageHost;
use pirap_application::session::{HostQuestion, PageResource};
use pirap_components::{ButtonKind, Modal, ModalKind, code, words};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::RequestScreen;
use super::model::{Home, RequestCommand};
use super::new_host::words_of_a_home;
use super::questions::Asking;
use crate::shared::{as_written, short_name};

const LABEL: f32 = 92.;
const MOST_LINES_OF_A_PATH: usize = 3;

pub(super) fn name_of(host: &PageHost) -> &str {
    if host.origin().starts_with("https://") {
        host.name()
    } else {
        host.origin()
    }
}

fn type_of(resource: PageResource) -> Msg {
    match resource {
        PageResource::Script => Msg::RequestPageHostScript,
        PageResource::Style => Msg::RequestPageHostStyle,
        PageResource::Image => Msg::RequestPageHostImage,
        PageResource::Media => Msg::RequestPageHostMedia,
        PageResource::Data => Msg::RequestPageHostData,
    }
}

fn row(label: impl Styled + IntoElement) -> Div {
    div()
        .flex()
        .gap(px(12.))
        .child(label.flex_none().w(px(LABEL)))
}

fn fact(label: Msg, value: impl Styled + IntoElement, cx: &App) -> Div {
    let label = words(label.text(cx)).text_color(tokens(cx).muted);
    row(label).child(value.flex_1().min_w_0())
}

fn where_it_counts(home: &Home, cx: &App) -> [Div; 2] {
    let counts = match home {
        Home::Folder(_) => Msg::RequestPageHostCountsFolder,
        _ => Msg::RequestPageHostCountsCollection,
    };
    let script = words(words_of_a_home(home, cx));
    [
        fact(Msg::RequestVaultScript, script, cx),
        fact(Msg::RequestPageHostAnswer, words(counts.text(cx)), cx),
    ]
}

fn outcome(label: Msg, about: Msg, cx: &App) -> Div {
    let label = words(label.text(cx)).font_weight(FontWeight::BOLD);
    row(label).child(words(about.text(cx)).flex_1().min_w_0())
}

impl RequestScreen {
    pub(super) fn page_question(
        &self,
        question: u64,
        name: &SharedString,
        counts_in: Option<&Home>,
        asked: &HostQuestion,
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let title = Msg::RequestPageHostTitle {
            host: name_of(&asked.host).to_owned(),
        };
        let about = Msg::RequestPageHostAbout {
            name: short_name(name),
        };
        let path = code(as_written(&asked.path)).line_clamp(MOST_LINES_OF_A_PATH);
        let resource = words(type_of(asked.resource).text(cx));
        let facts = div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .px(px(14.))
            .py(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.sunk)
            .children(
                counts_in
                    .into_iter()
                    .flat_map(|home| where_it_counts(home, cx)),
            )
            .child(fact(Msg::RequestPageHostFile, path, cx))
            .child(fact(Msg::RequestPageHostType, resource, cx));
        let locked = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(Icon::Shield.sized(14.).text_color(tokens.accent))
            .child(
                words(Msg::RequestPageHostLocked.text(cx))
                    .flex_1()
                    .min_w_0()
                    .text_color(tokens.muted),
            );
        let answer = |is_agreed| RequestCommand::AnswerPageHost {
            question,
            is_agreed,
        };
        Modal::new(
            "page-question",
            title.text(cx),
            ModalKind::Question,
            &asking.focus,
        )
        .about(words(about.text(cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .pt(px(4.))
                .pb(px(12.))
                .child(facts)
                .child(outcome(
                    Msg::RequestPageHostAllow,
                    Msg::RequestPageHostAllowAbout,
                    cx,
                ))
                .child(outcome(
                    Msg::RequestPageHostRefuse,
                    Msg::RequestPageHostRefuseAbout,
                    cx,
                ))
                .child(locked),
        )
        .action(
            self.button("allow-page-host", Msg::RequestPageHostYes, answer(true), cx)
                .kind(ButtonKind::Danger),
        )
        .space()
        .action(
            self.button(
                "refuse-page-host",
                Msg::RequestPageHostRefuse,
                answer(false),
                cx,
            )
            .primary()
            .safe(&asking.focus),
        )
        .into_any_element()
    }
}
