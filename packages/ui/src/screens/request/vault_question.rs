use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, SharedString, div, px};
use pirap_application::ports::{ScriptMoment, VaultAction, VaultQuestion};
use pirap_components::{ButtonKind, Modal, ModalKind, code, words};
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::RequestScreen;
use super::group::folder_in_the_workspace;
use super::model::RequestCommand;
use super::questions::Asking;
use crate::shared::{as_written, name_in_a_button, short_name};

const LABEL: f32 = 92.;

pub(super) fn stage_of(moment: ScriptMoment) -> Msg {
    match moment {
        ScriptMoment::BeforeRequest => Msg::ScriptBefore,
        ScriptMoment::AfterAnswer => Msg::ScriptAfter,
    }
}

fn script_of(asked: &VaultQuestion, cx: &App) -> Msg {
    let name = short_name(&asked.script.title);
    let stage = stage_of(asked.script.moment).text(cx).to_string();
    match asked.line {
        Some(line) => Msg::RequestVaultScriptLine {
            name,
            stage,
            line: digits(u64::from(line)),
        },
        None => Msg::RequestVaultScriptAt { name, stage },
    }
}

fn verb_of(asked: &VaultQuestion) -> Msg {
    match asked.action {
        VaultAction::Read => Msg::RequestVaultRead,
        VaultAction::Write if asked.is_in_the_vault => Msg::RequestVaultReplace,
        VaultAction::Write => Msg::RequestVaultWrite,
        VaultAction::Delete => Msg::RequestVaultDelete,
    }
}

fn refusal_of(asked: &VaultQuestion) -> Msg {
    match (asked.script.moment, asked.action) {
        (ScriptMoment::BeforeRequest, _) => Msg::RequestVaultRefuseBefore,
        (ScriptMoment::AfterAnswer, VaultAction::Read) => Msg::RequestVaultRefuseAfterRead,
        (ScriptMoment::AfterAnswer, VaultAction::Write | VaultAction::Delete) => {
            Msg::RequestVaultRefuseAfter
        }
    }
}

fn row(label: Msg, cx: &App) -> gpui_kit::Div {
    div().flex().gap(px(12.)).child(
        words(label.text(cx))
            .flex_none()
            .w(px(LABEL))
            .text_color(tokens(cx).muted),
    )
}

fn said(label: Msg, value: impl Into<SharedString>, cx: &App) -> gpui_kit::Div {
    row(label, cx).child(words(value).min_w_0())
}

fn outcome(label: Msg, about: Msg, cx: &App) -> gpui_kit::Div {
    row(label, cx).child(words(about.text(cx)).flex_1().min_w_0())
}

impl RequestScreen {
    pub(super) fn vault_question(
        &self,
        question: u64,
        asked: &VaultQuestion,
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let title = short_name(&asked.collection_title);
        let folder = as_written(&folder_in_the_workspace(&asked.collection));
        let wanted = row(Msg::RequestVaultWants, cx).child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .child(words(verb_of(asked).text(cx)))
                .child(code(short_name(asked.name.as_str())).min_w_0()),
        );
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
            .child(said(Msg::RequestVaultCollection, title.clone(), cx))
            .child(said(Msg::RequestHostSource, folder, cx).text_color(tokens.muted))
            .child(said(
                Msg::RequestVaultScript,
                script_of(asked, cx).text(cx),
                cx,
            ))
            .child(wanted);
        let allow = Msg::RequestVaultAllowAbout {
            name: title.clone(),
        };
        let only_you = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(Icon::Shield.sized(14.).text_color(tokens.accent))
            .child(words(Msg::RequestVaultOnlyYou.text(cx)).text_color(tokens.muted));
        let answer = |is_agreed| RequestCommand::AnswerVault {
            question,
            is_agreed,
        };
        Modal::new(
            "vault-question",
            Msg::RequestVaultTitle { name: title }.text(cx),
            ModalKind::Question,
            &asking.focus,
        )
        .about(words(Msg::RequestVaultAbout.text(cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .pt(px(4.))
                .pb(px(12.))
                .child(facts)
                .child(outcome(Msg::RequestVaultAllow, allow, cx))
                .child(outcome(Msg::RequestVaultRefuse, refusal_of(asked), cx))
                .child(only_you),
        )
        .action(
            self.button(
                "allow-vault",
                Msg::RequestVaultYes {
                    name: name_in_a_button(&asked.collection_title),
                },
                answer(true),
                cx,
            )
            .kind(ButtonKind::Danger),
        )
        .space()
        .action(
            self.button("refuse-vault", Msg::RequestVaultRefuse, answer(false), cx)
                .primary()
                .safe(&asking.focus),
        )
        .into_any_element()
    }
}
