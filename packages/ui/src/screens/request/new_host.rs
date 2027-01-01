use std::collections::BTreeSet;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, SharedString, div, px};
use pirap_components::{ButtonKind, Modal, ModalKind, code, rich, words};
use pirap_domain::{Carried, Delivery, Destination, Speaks, Through};
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::RequestScreen;
use super::model::{Home, Leaving, Part, RequestCommand, Source};
use super::questions::Asking;
use crate::shared::{as_written, short_name};

const TALLEST: f32 = 260.;

fn last_part(text: &str) -> &str {
    text.rsplit('/').next().unwrap_or(text)
}

fn what(delivery: &Delivery, cx: &App) -> (Msg, String) {
    match &delivery.what {
        Carried::Secret { slot, .. } => {
            let slot = slot.to_string();
            (Msg::RequestHostSecret, short_name(last_part(&slot)))
        }
        Carried::Certificate { written, .. } => {
            (Msg::RequestHostCertificate, short_name(last_part(written)))
        }
        Carried::Attached { written, .. } => (Msg::RequestHostFile, short_name(last_part(written))),
        Carried::Script { document } => {
            let parts = document.as_str().split('/').nth(1);
            let name = parts.unwrap_or(document.file_stem());
            (Msg::RequestHostScript, short_name(name))
        }
        Carried::Cookies => (
            Msg::RequestHostCookies,
            Msg::RequestHostCookiesKept.text(cx).to_string(),
        ),
    }
}

pub(super) fn words_of_a_home(home: &Home, cx: &App) -> String {
    let named = |kind: Msg, name: &str| format!("{} {}", kind.text(cx), short_name(name));
    match home {
        Home::ThisRequest => Msg::RequestHostThisRequest.text(cx).to_string(),
        Home::Globals => Msg::CardGlobal.text(cx).to_string(),
        Home::Environment(name) => named(Msg::EnvironmentLabel, name),
        Home::Collection(name) => named(Msg::GroupCollection, name),
        Home::Folder(name) => named(Msg::GroupFolder, name),
        Home::Other(name) => short_name(name),
    }
}

fn words_of_a_source(source: &Source, cx: &App) -> String {
    match source {
        Source::File(path) => short_name(path),
        Source::Document { part: None, home } => words_of_a_home(home, cx),
        Source::Document {
            part: Some(part),
            home,
        } => {
            let part = match part {
                Part::Auth => Msg::AuthTab,
                Part::Proxy => Msg::ConfigProxy,
                Part::Certificate => Msg::RequestHostCertificate,
            };
            let said = Msg::RequestHostPartOf {
                part: part.text(cx).to_string(),
                home: words_of_a_home(home, cx),
            };
            said.text(cx).to_string()
        }
    }
}

fn file_elsewhere(what: &Carried) -> Option<&str> {
    match what {
        Carried::Certificate {
            file, is_elsewhere, ..
        }
        | Carried::Attached {
            file, is_elsewhere, ..
        } => is_elsewhere.then_some(file),
        Carried::Secret { .. } | Carried::Script { .. } | Carried::Cookies => None,
    }
}

fn warnings(delivery: &Delivery) -> Vec<Msg> {
    let to = &delivery.to;
    let mut said = Vec::new();
    if let Some(file) = file_elsewhere(&delivery.what) {
        said.push(Msg::RequestHostLeadsTo {
            file: as_written(file).to_string(),
        });
    }
    if !to.is_tls {
        said.push(Msg::RequestHostPlain);
    } else if !to.is_certificate_checked {
        said.push(Msg::RequestHostUnchecked);
    }
    if let Through::Proxy { server, .. } = &to.through {
        said.push(Msg::RequestHostProxy {
            proxy: with_its_script(server.clone(), to.through.proxy_in_its_script()),
        });
    }
    if to.sends_auth_to_other_hosts {
        said.push(Msg::RequestHostOthers);
    }
    if matches!(delivery.what, Carried::Script { .. }) {
        said.push(Msg::RequestHostScriptAbout);
    }
    said
}

fn place_of(to: &Destination) -> String {
    let scheme = match to.speaks {
        Speaks::Socks => "socks5",
        Speaks::Http if to.is_tls => "https",
        Speaks::Http => "http",
    };
    let place = format!("{scheme}://{}:{}", to.host, to.port);
    with_its_script(place, to.host_in_its_script())
}

fn with_its_script(place: String, name: Option<String>) -> String {
    let place = as_written(&place);
    match name {
        Some(name) => format!("{place} ({})", as_written(&name)),
        None => place.to_string(),
    }
}

fn title_of(leaving: &[Leaving], cx: &App) -> Msg {
    let deliveries: Vec<&Delivery> = leaving.iter().map(|one| &one.delivery).collect();
    let hosts: BTreeSet<&str> = deliveries.iter().map(|one| one.to.host.as_str()).collect();
    let mut hosts = hosts.into_iter();
    match (hosts.next(), hosts.next(), deliveries.as_slice()) {
        (Some(host), None, [one]) if matches!(one.what, Carried::Script { .. }) => {
            Msg::RequestHostTitleScript {
                name: what(one, cx).1,
                host: as_written(host).to_string(),
            }
        }
        (Some(host), None, [one]) => Msg::RequestHostTitle {
            secret: what(one, cx).1,
            host: as_written(host).to_string(),
        },
        (Some(host), None, _) => Msg::RequestHostTitleMany {
            host: as_written(host).to_string(),
        },
        _ => Msg::RequestHostTitleHosts,
    }
}

impl RequestScreen {
    pub(super) fn new_host(
        &self,
        question: u64,
        name: &SharedString,
        leaving: &[Leaving],
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let rows = leaving.iter().enumerate().map(|(index, leaving)| {
            let Leaving { delivery, source } = leaving;
            let (kind, name) = what(delivery, cx);
            let warnings = warnings(delivery).into_iter().map(|said| {
                words(said.text(cx))
                    .max_w_full()
                    .text_color(tokens.amber)
                    .into_any_element()
            });
            let labelled = |label: Msg| {
                let label = words(label.text(cx)).flex_none().w(px(72.));
                div()
                    .flex()
                    .gap(px(12.))
                    .child(label.text_color(tokens.muted))
            };
            let line = |label: Msg, value: String| labelled(label).child(code(value).min_w_0());
            let source = source.as_ref().map(|source| {
                let said = words(words_of_a_source(source, cx)).min_w_0();
                labelled(Msg::RequestHostSource).child(said.text_color(tokens.muted))
            });
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .px(px(14.))
                .py(px(10.))
                .when(index > 0, |row| row.border_t_1().border_color(tokens.line))
                .child(line(kind, name).font_weight(FontWeight::SEMIBOLD))
                .children(source)
                .child(line(Msg::RequestHostTo, place_of(&delivery.to)))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(12.))
                        .pl(px(84.))
                        .children(warnings),
                )
        });
        let rows: Vec<_> = rows.collect();
        let answer = |is_agreed| RequestCommand::AnswerNewHost {
            question,
            is_agreed,
        };
        let about = Msg::RequestHostAbout {
            name: short_name(&self.name(name, cx)),
            count: digits(leaving.len() as u64),
        };
        Modal::new(
            "new-host",
            title_of(leaving, cx).text(cx),
            ModalKind::Question,
            &asking.focus,
        )
        .about(rich(&about, cx))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .pt(px(4.))
                .pb(px(12.))
                .child(
                    div()
                        .id("new-host-list")
                        .overflow_y_scroll()
                        .max_h(px(TALLEST))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(tokens.line)
                        .bg(tokens.sunk)
                        .children(rows),
                )
                .child(words(Msg::RequestHostAfter.text(cx)).text_color(tokens.muted)),
        )
        .action(
            self.button("approve-host", Msg::RequestHostYes, answer(true), cx)
                .kind(ButtonKind::Danger),
        )
        .space()
        .action(
            self.button("refuse-host", Msg::RequestHostNo, answer(false), cx)
                .primary()
                .safe(&asking.focus),
        )
        .into_any_element()
    }
}
