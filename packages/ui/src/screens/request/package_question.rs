use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, FontWeight, Role, ScrollHandle, SharedString, Window, div, px,
    relative,
};
use pirap_application::ports::{PackageQuestion, ScriptMoment};
use pirap_components::{KeyScroll, Modal, ModalKind, Named as _, code, rich, words};
use pirap_domain::Registry;
use pirap_icons::Icon;
use pirap_text::{Msg, digits, megabytes};
use pirap_themes::tokens;

use super::RequestScreen;
use super::model::RequestCommand;
use super::questions::Asking;
use super::vault_question::stage_of;
use crate::shared::{as_written, short_name};

const LABEL: f32 = 104.;
const LIST_HEIGHT: f32 = 116.;
const NEED_HEIGHT: f32 = 23.;
const NEEDS_IN_SIGHT: usize = 5;

pub(super) struct PackageNeeds {
    keys: KeyScroll,
    scroll: ScrollHandle,
}

impl PackageNeeds {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            keys: KeyScroll::new(NEED_HEIGHT, cx),
            scroll: ScrollHandle::new(),
        }
    }

    fn scrolls(&self, count: usize) -> bool {
        count > NEEDS_IN_SIGHT || self.scroll.max_offset().y > px(0.)
    }
}

fn script_of(asked: &PackageQuestion, cx: &App) -> Msg {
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

fn registry(of: Registry) -> &'static str {
    match of {
        Registry::Npm => "npm",
        Registry::Jsr => "jsr",
    }
}

fn row(label: Msg, cx: &App) -> Div {
    div().flex().gap(px(12.)).child(
        words(label.text(cx))
            .flex_none()
            .w(px(LABEL))
            .text_color(tokens(cx).muted),
    )
}

fn said(label: Msg, value: impl Into<SharedString>, cx: &App) -> Div {
    row(label, cx).child(words(value).min_w_0())
}

fn from(asked: &PackageQuestion, cx: &App) -> Div {
    let hosts = asked.hosts.iter().map(|host| code(as_written(host)));
    row(Msg::RequestPackageFrom, cx).child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .min_w_0()
            .child(words(format!(
                "{},",
                registry(asked.wanted.name.registry())
            )))
            .children(hosts),
    )
}

fn also_needs(asked: &PackageQuestion, needs: &PackageNeeds, window: &Window, cx: &App) -> Div {
    let tokens = tokens(cx);
    let others = asked.packages.iter().filter(|one| one.id != asked.wanted);
    let rows: Vec<AnyElement> = others
        .enumerate()
        .map(|(number, one)| {
            let name = format!("{} {}", one.id.name.as_str(), one.id.version);
            let size = match one.size {
                Some(size) => megabytes(size),
                None => Msg::RequestPackageSizeNone.text(cx).to_string(),
            };
            div()
                .id(("package-need", number))
                .test_support()
                .role(Role::ListItem)
                .named(format!("{name} {size}"))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .child(code(name).min_w_0())
                .child(words(size).flex_none().text_color(tokens.muted))
                .into_any_element()
        })
        .collect();
    let row = row(Msg::RequestPackageAlso, cx);
    if rows.is_empty() {
        return row.child(words(Msg::RequestPackageNone.text(cx)));
    }
    let scrolls = needs.scrolls(rows.len());
    let list = div()
        .id("package-needs-rows")
        .track_scroll(&needs.scroll)
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(3.))
        .max_h(px(LIST_HEIGHT))
        .children(rows);
    let frame = div()
        .id("package-needs")
        .role(Role::List)
        .named(Msg::RequestPackageAlso.text(cx))
        .flex_1()
        .min_w_0();
    if !scrolls {
        return row.child(frame.test_support().child(list));
    }
    let list = list.into_any_element();
    row.child(needs.keys.around(frame, &needs.scroll, list, window, cx))
}

fn size_of(asked: &PackageQuestion, cx: &App) -> SharedString {
    let known = asked.packages.iter().filter_map(|one| one.size).count();
    if known == 0 {
        return Msg::RequestPackageSizeNone.text(cx);
    }
    let mut size = megabytes(asked.size);
    if known < asked.packages.len() {
        size = Msg::RequestPackageSizeAtLeast { size }.text(cx).to_string();
    }
    if asked.packages.len() == 1 {
        return size.into();
    }
    Msg::RequestPackageSizeAll {
        size,
        packages: digits(asked.packages.len() as u64),
    }
    .text(cx)
}

pub(super) fn space_meter(id: &'static str, bytes: u64, most: u64, cx: &App) -> Div {
    let tokens = tokens(cx);
    let share = (bytes as f64 / most.max(1) as f64).clamp(0., 1.);
    let is_over = bytes > most;
    let said = Msg::RequestPackageTotalOf {
        used: megabytes(bytes).trim_end_matches(" MB").to_owned(),
        most: megabytes(most),
    }
    .text(cx);
    let bar = div()
        .id(id)
        .test_support()
        .role(Role::Meter)
        .named(Msg::RequestPackageTotal.text(cx))
        .aria_numeric_value((share * 100.).round())
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .flex_1()
        .h(px(8.))
        .rounded_full()
        .overflow_hidden()
        .bg(tokens.meter)
        .child(div().w(relative(share as f32)).h_full().bg(if is_over {
            tokens.red
        } else {
            tokens.accent
        }));
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .flex_1()
        .min_w_0()
        .child(bar)
        .child(
            words(said)
                .flex_none()
                .when(is_over, |said| said.font_weight(FontWeight::BOLD)),
        )
}

fn outcome(label: Msg, about: Msg, cx: &App) -> Div {
    row(label, cx).child(rich(&about, cx).flex_1().min_w_0())
}

impl RequestScreen {
    pub(super) fn package_question(
        &self,
        question: u64,
        asked: &PackageQuestion,
        asking: &Asking,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let after = asked.used.saturating_add(asked.size);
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
            .child(said(
                Msg::RequestVaultScript,
                script_of(asked, cx).text(cx),
                cx,
            ))
            .child(
                row(Msg::RequestPackageVersion, cx)
                    .child(code(asked.wanted.version.to_string()).min_w_0()),
            )
            .child(from(asked, cx))
            .child(also_needs(asked, &asking.needs, window, cx))
            .child(said(Msg::RequestPackageSize, size_of(asked, cx), cx))
            .child(
                row(Msg::RequestPackageTotal, cx)
                    .items_center()
                    .child(space_meter("package-total", after, asked.most, cx)),
            );
        let refusal = match asked.script.moment {
            ScriptMoment::BeforeRequest => Msg::RequestPackageRefuseBefore,
            ScriptMoment::AfterAnswer => Msg::RequestPackageRefuseAfter,
        };
        let only_you = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(Icon::Shield.sized(14.).text_color(tokens.accent))
            .child(words(Msg::RequestVaultOnlyYou.text(cx)).text_color(tokens.muted));
        let answer = |is_agreed| RequestCommand::AnswerPackages {
            question,
            is_agreed,
        };
        let title = Msg::RequestPackageTitle {
            name: asked.wanted.name.as_str().to_owned(),
        };
        Modal::new(
            "package-question",
            title.text(cx),
            ModalKind::Question,
            &asking.focus,
        )
        .about(words(Msg::RequestPackageAbout.text(cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .pt(px(4.))
                .pb(px(12.))
                .child(facts)
                .child(outcome(
                    Msg::RequestPackageDownload,
                    Msg::RequestPackageDownloadAbout,
                    cx,
                ))
                .child(outcome(Msg::RequestPackageRefuse, refusal, cx))
                .child(only_you),
        )
        .action(self.button(
            "download-packages",
            Msg::RequestPackageDownload,
            answer(true),
            cx,
        ))
        .space()
        .action(
            self.button(
                "refuse-packages",
                Msg::RequestPackageRefuse,
                answer(false),
                cx,
            )
            .primary()
            .safe(&asking.focus),
        )
        .into_any_element()
    }
}
