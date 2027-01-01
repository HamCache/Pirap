use std::collections::BTreeSet;
use std::path::Path;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, SharedString, div, px};
use pirap_components::{ButtonKind, Modal, ModalKind, code, rich, words};
use pirap_domain::{Carried, Delivery, Destination, DocPath, Speaks, Through};
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::RequestScreen;
use super::model::RequestCommand;
use super::questions::Asking;

const TALLEST: f32 = 260.;

fn last_part(text: &str) -> &str {
    text.rsplit('/').next().unwrap_or(text)
}

fn what(delivery: &Delivery, cx: &App) -> (Msg, String) {
    match &delivery.what {
        Carried::Secret { slot, .. } => {
            let slot = slot.to_string();
            (Msg::RequestHostSecret, last_part(&slot).to_owned())
        }
        Carried::Certificate { written, .. } => {
            (Msg::RequestHostCertificate, last_part(written).to_owned())
        }
        Carried::Attached { written, .. } => (Msg::RequestHostFile, last_part(written).to_owned()),
        Carried::Script { document } => {
            let parts = document.as_str().split('/').nth(1);
            let name = parts.unwrap_or(document.file_stem()).to_owned();
            (Msg::RequestHostScript, name)
        }
        Carried::Cookies => (
            Msg::RequestHostCookies,
            Msg::RequestHostCookiesKept.text(cx).to_string(),
        ),
    }
}

fn file_behind_a_link(what: &Carried) -> Option<&str> {
    match what {
        Carried::Certificate { file, written, .. } | Carried::Attached { file, written, .. } => {
            (!Path::new(file).ends_with(written)).then_some(file)
        }
        Carried::Secret { .. } | Carried::Script { .. } | Carried::Cookies => None,
    }
}

fn warnings(delivery: &Delivery) -> Vec<Msg> {
    let to = &delivery.to;
    let mut said = Vec::new();
    if let Some(file) = file_behind_a_link(&delivery.what) {
        said.push(Msg::RequestHostLeadsTo {
            file: file.to_owned(),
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
    match name {
        Some(name) => format!("{place} ({name})"),
        None => place,
    }
}

fn title_of(deliveries: &[Delivery], cx: &App) -> Msg {
    let hosts: BTreeSet<&str> = deliveries.iter().map(|one| one.to.host.as_str()).collect();
    let mut hosts = hosts.into_iter();
    match (hosts.next(), hosts.next(), deliveries) {
        (Some(host), None, [one]) if matches!(one.what, Carried::Script { .. }) => {
            Msg::RequestHostTitleScript {
                name: what(one, cx).1,
                host: host.to_owned(),
            }
        }
        (Some(host), None, [one]) => Msg::RequestHostTitle {
            secret: what(one, cx).1,
            host: host.to_owned(),
        },
        (Some(host), None, _) => Msg::RequestHostTitleMany {
            host: host.to_owned(),
        },
        _ => Msg::RequestHostTitleHosts,
    }
}

impl RequestScreen {
    pub(super) fn new_host(
        &self,
        path: &DocPath,
        name: &SharedString,
        deliveries: &[Delivery],
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let rows = deliveries.iter().enumerate().map(|(index, delivery)| {
            let (kind, name) = what(delivery, cx);
            let warnings = warnings(delivery).into_iter().map(|said| {
                words(said.text(cx))
                    .text_color(tokens.amber)
                    .into_any_element()
            });
            let line = |label: Msg, value: String| {
                div()
                    .flex()
                    .gap(px(12.))
                    .child(
                        words(label.text(cx))
                            .flex_none()
                            .w(px(72.))
                            .text_color(tokens.muted),
                    )
                    .child(code(value).min_w_0())
            };
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .px(px(14.))
                .py(px(10.))
                .when(index > 0, |row| row.border_t_1().border_color(tokens.line))
                .child(line(kind, name).font_weight(FontWeight::SEMIBOLD))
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
            path: path.clone(),
            is_agreed,
        };
        let about = Msg::RequestHostAbout {
            name: self.name(name, cx).to_string(),
            count: digits(deliveries.len() as u64),
        };
        Modal::new(
            "new-host",
            title_of(deliveries, cx).text(cx),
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
