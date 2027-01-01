use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FontWeight, Role, SharedString, Stateful, div, px,
};
use pirap_application::ports::{AddedHeader, AddedState, AddedValue};
use pirap_components::{Check, Columns, Named as _, Press, Track, code, words};
use pirap_domain::request::{Auth, AuthKind, Place};
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::screens::request::RequestScreen;
use crate::screens::request::model::{Page, RequestChange};
use crate::shared::Command;

const ROW: f32 = 34.;
const DOTS: &str = "••••••••••••";
const AUTHORIZATION: &str = "Authorization";
const COOKIE: &str = "Cookie";
const COLUMNS: Columns<4> = Columns {
    tracks: [
        Track::Fixed(28.),
        Track::Share(1.),
        Track::Share(1.),
        Track::Share(1.),
    ],
    padding: 16.,
    gap: 12.,
};

pub(super) struct Row {
    name: String,
    value: SharedString,
    source: Msg,
    is_sent: bool,
    can_be_switched: bool,
}

pub(super) fn rows(page: &Page, cx: &App) -> Vec<Row> {
    let from_auth = from_the_auth(page, cx);
    let key = from_auth.as_ref().map(|row| row.name.clone());
    let others = page.around.added_headers.iter();
    let others = others.map(|header| of_pirap(header, page, key.as_deref(), cx));
    from_auth.into_iter().chain(others).collect()
}

fn is_typed(page: &Page, name: &str) -> bool {
    let mut typed = page.request.headers.iter();
    typed.any(|header| header.enabled && header.name.trim().eq_ignore_ascii_case(name))
}

fn from_the_auth(page: &Page, cx: &App) -> Option<Row> {
    let above = page.around.auth_above.as_ref().map(|above| &above.auth);
    let data = page.request.auth.as_ref().or(above)?;
    let kind = AuthKind::of(data).ok()?;
    let auth = Auth::read(kind, &|field| data.text(field)).ok()?;
    let (name, value) = written_by(&auth, cx)?;
    let is_replaced = is_typed(page, &name);
    Some(Row {
        name,
        value,
        source: if is_replaced {
            Msg::HeadersYours
        } else {
            Msg::HeadersFromAuth
        },
        is_sent: !is_replaced,
        can_be_switched: false,
    })
}

fn written_by(auth: &Auth, cx: &App) -> Option<(String, SharedString)> {
    let hidden = |prefix: &str| SharedString::from(format!("{prefix} {DOTS}").trim().to_owned());
    let authorization = |value: SharedString| Some((AUTHORIZATION.to_owned(), value));
    let later = || authorization(Msg::HeadersWhenSent.text(cx));
    match auth {
        Auth::None => None,
        Auth::Bearer { prefix, .. } => authorization(hidden(prefix)),
        Auth::Basic { .. } => authorization(hidden("Basic")),
        Auth::ApiKey { name, place, .. } => {
            let is_a_header = *place == Place::Header && !name.is_empty();
            is_a_header.then(|| (name.clone(), hidden("")))
        }
        Auth::Jwt(jwt) => (jwt.place == Place::Header)
            .then(|| authorization(hidden(&jwt.prefix)))
            .flatten(),
        Auth::OAuth2(login) => (login.place == Place::Header)
            .then(|| authorization(hidden(&login.prefix)))
            .flatten(),
        Auth::OpenIdConnect(connect) => (connect.login.place == Place::Header)
            .then(|| authorization(hidden(&connect.login.prefix)))
            .flatten(),
        Auth::OAuth1(signed) => (signed.place != Place::Query).then(later).flatten(),
        Auth::AwsSignature(signed) => (signed.place != Place::Query).then(later).flatten(),
        Auth::Digest(_) | Auth::Ntlm(_) | Auth::Hawk(_) | Auth::EdgeGrid(_) => later(),
    }
}

fn of_pirap(header: &AddedHeader, page: &Page, key: Option<&str>, cx: &App) -> Row {
    let value = match &header.value {
        AddedValue::Text(text) => text.clone().into(),
        AddedValue::FoundWhenSent => Msg::HeadersWhenSent.text(cx),
        AddedValue::FromTheCookies => Msg::HeadersSavedCookies.text(cx),
    };
    let is_the_keys = key.is_some_and(|key| key.eq_ignore_ascii_case(header.name));
    let source = match (header.state, header.name) {
        (AddedState::Replaced, name) if !is_typed(page, name) && is_the_keys => {
            Msg::HeadersAuthInstead
        }
        (AddedState::Replaced, _) => Msg::HeadersYours,
        (_, "Host") => Msg::HeadersFromUrl,
        (_, "Content-Type" | "Content-Length" | "Transfer-Encoding") => Msg::HeadersFromBody,
        (_, COOKIE) => Msg::HeadersInCookies,
        _ => Msg::HeadersByPirap,
    };
    let is_fixed = matches!(header.name, COOKIE | "Transfer-Encoding");
    Row {
        name: header.name.to_owned(),
        value,
        source,
        is_sent: header.state == AddedState::Sent,
        can_be_switched: !is_fixed && header.state != AddedState::Replaced,
    }
}

fn switched(off: &[String], name: &str, is_on: bool) -> Vec<String> {
    let others = off.iter().filter(|other| !other.eq_ignore_ascii_case(name));
    let mut off: Vec<String> = others.cloned().collect();
    if !is_on {
        off.push(name.to_owned());
    }
    off
}

fn switch(row: &Row, page: &Page, screen: Entity<RequestScreen>, cx: &App) -> Check {
    let name = row.name.clone();
    let off = page.request.added_headers_off.clone();
    let label = Msg::HeadersSend { name: name.clone() };
    Check::new(
        SharedString::from(format!("send-{name}")),
        label.text(cx),
        row.is_sent,
        move |is_on, _, cx| {
            let change = RequestChange::AddedHeadersOff(switched(&off, &name, is_on));
            screen.update(cx, |screen, cx| screen.change(change, cx));
        },
    )
    .disabled(!row.can_be_switched)
}

fn cookies_link(text: SharedString, screen: Entity<RequestScreen>, cx: &App) -> AnyElement {
    Press::new("open-cookies", text.clone())
        .radius(4.)
        .flex_none()
        .text_color(tokens(cx).accent)
        .font_weight(FontWeight::SEMIBOLD)
        .on_click(move |_, _, cx| {
            screen
                .read(cx)
                .outbox
                .clone()
                .send(Command::OpenCookies, cx)
        })
        .child(words(text))
        .into_any_element()
}

fn line(
    index: usize,
    row: &Row,
    check: Check,
    screen: Entity<RequestScreen>,
    cx: &App,
) -> Stateful<Div> {
    let tokens = tokens(cx);
    let name = SharedString::from(row.name.clone());
    let source = row.source.text(cx);
    let cell = |column: usize, text: SharedString| {
        COLUMNS
            .cell(column)
            .text_color(tokens.muted)
            .child(words(text).truncate())
    };
    COLUMNS
        .row()
        .id(("added-header", index))
        .role(Role::Row)
        .named(name.clone())
        .h(px(ROW))
        .border_b_1()
        .border_color(tokens.line)
        .text_size(px(12.5))
        .child(COLUMNS.cell(0).child(check))
        .child(COLUMNS.cell(1).child(code(name).truncate()))
        .child(cell(2, row.value.clone()))
        .child(match row.source {
            Msg::HeadersInCookies => COLUMNS.cell(3).child(cookies_link(source, screen, cx)),
            _ => cell(3, source),
        })
}

pub(super) fn lines(rows: &[Row], page: &Page, cx: &mut Context<RequestScreen>) -> Vec<AnyElement> {
    let screen = cx.entity();
    let lines = rows.iter().enumerate();
    let lines = lines.map(|(index, row)| {
        let check = switch(row, page, screen.clone(), cx);
        line(index, row, check, screen.clone(), cx).into_any_element()
    });
    lines.collect()
}
