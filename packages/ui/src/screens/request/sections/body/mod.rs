mod forms;
mod raw;
mod schema;

use std::cell::RefCell;

#[cfg(feature = "perf")]
use gpui_kit::Entity;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, SharedString, Window, div, px};
#[cfg(feature = "perf")]
use pirap_components::CodeText;
use pirap_components::{Button, Choice, Dropdown, Mark, RowId, words};
use pirap_domain::HeaderEntry;
use pirap_domain::request::{self, BodyKind, RawLanguage, Request};
use pirap_text::Msg;
use pirap_themes::tokens;

use super::{Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::card::follow_with_the_card;
use crate::screens::request::inputs::{EntryTable, TextBox};
use crate::screens::request::model::{Page, RequestChange, RowIsGone};

const CONTENT_TYPE: &str = "Content-Type";

pub(super) struct Body {
    content_type: TextBox,
    form: forms::FormTable,
    urlencoded: EntryTable,
    raw: raw::Raw,
    graphql: raw::GraphQlView,
}

impl Body {
    #[cfg(feature = "perf")]
    pub fn code(&self) -> &Entity<CodeText> {
        self.raw.code()
    }

    pub(super) fn point_at(
        &mut self,
        body: &request::Body,
        row: usize,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) {
        if matches!(body, request::Body::FormData { .. }) {
            self.form.point_at_description(row, window, cx);
        } else {
            self.urlencoded.point_at_description(row, window, cx);
        }
    }

    pub fn attach(
        &mut self,
        row: RowId,
        written: String,
        request: &request::Request,
        cx: &mut Context<RequestScreen>,
    ) -> Result<Option<RequestChange>, RowIsGone> {
        self.form.attach(row, written, request, cx)
    }
}

fn is_content_type(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case(CONTENT_TYPE)
}

fn own_content_type(request: &Request) -> Option<&HeaderEntry> {
    let mut headers = request.headers.iter();
    headers.find(|header| header.enabled && is_content_type(&header.name))
}

fn typed_content_type(request: &Request) -> String {
    own_content_type(request).map_or_else(String::new, |header| header.value.clone())
}

type TakenOut = RefCell<Vec<(usize, HeaderEntry)>>;

fn with_content_type(typed: &str, request: &Request, cleared: &TakenOut) -> Option<RequestChange> {
    let is_own = |header: &HeaderEntry| header.enabled && is_content_type(&header.name);
    let mut headers = request.headers.clone();
    let own = headers.iter_mut().find(|header| is_own(header));
    match own {
        Some(_) if typed.is_empty() => {
            let (own, others): (Vec<_>, Vec<_>) = headers
                .into_iter()
                .enumerate()
                .partition(|(_, header)| is_own(header));
            cleared.replace(own);
            headers = others.into_iter().map(|(_, header)| header).collect();
        }
        Some(own) => typed.clone_into(&mut own.value),
        None if typed.is_empty() => return None,
        None => {
            let mut back = cleared.borrow().clone();
            if back.is_empty() {
                back.push((headers.len(), HeaderEntry::new(CONTENT_TYPE, "")));
            }
            typed.clone_into(&mut back.first_mut()?.1.value);
            for (place, header) in back {
                headers.insert(place.min(headers.len()), header);
            }
        }
    }
    Some(RequestChange::Headers(headers))
}

fn content_type_hint(page: &Page, cx: &App) -> SharedString {
    let off = &page.request.added_headers_off;
    if off.iter().any(|name| is_content_type(name)) {
        return Msg::BodyContentTypeOff.text(cx);
    }
    match &page.request.body {
        request::Body::None { .. } | request::Body::Binary { .. } => {
            Msg::BodyContentTypeAuto.text(cx)
        }
        request::Body::FormData { .. } => "multipart/form-data".into(),
        request::Body::Urlencoded { .. } => "application/x-www-form-urlencoded".into(),
        request::Body::Raw { language, .. } => language.content_type().into(),
        request::Body::GraphQl(_) => "application/json".into(),
    }
}

fn kinds(cx: &App) -> Vec<Choice<BodyKind>> {
    let choice = |kind, title: &'static str, about: Msg| Choice::new(kind, title, about.text(cx));
    vec![
        choice(BodyKind::None, "none", Msg::BodyAboutNone),
        choice(BodyKind::FormData, "form-data", Msg::BodyAboutForm),
        choice(
            BodyKind::Urlencoded,
            "x-www-form-urlencoded",
            Msg::BodyAboutUrlencoded,
        ),
        choice(BodyKind::Raw, "raw", Msg::BodyAboutRaw),
        choice(BodyKind::Binary, "binary", Msg::BodyAboutBinary),
        choice(BodyKind::GraphQl, "GraphQL", Msg::BodyAboutGraphql),
    ]
}

fn languages(cx: &App) -> Vec<Choice<RawLanguage>> {
    let choice = |language: RawLanguage| {
        let (title, about) = match language {
            RawLanguage::Json => ("JSON".into(), Msg::BodyAboutJson.text(cx)),
            RawLanguage::Text => (Msg::TableText.text(cx), Msg::BodyAboutText.text(cx)),
            RawLanguage::Javascript => ("JavaScript".into(), language.content_type().into()),
            RawLanguage::Html => ("HTML".into(), language.content_type().into()),
            RawLanguage::Xml => ("XML".into(), language.content_type().into()),
        };
        Choice::new(language, SharedString::clone(&title), about)
    };
    RawLanguage::ALL.map(choice).to_vec()
}

impl RequestScreen {
    fn change_body(
        &mut self,
        make: impl FnOnce(&request::Body) -> request::Body,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = &self.model.page else {
            return;
        };
        let body = make(&page.request.body);
        if body != page.request.body {
            self.change(RequestChange::Body(body), cx);
        }
    }
}

fn in_language(body: &request::Body, chosen: RawLanguage) -> request::Body {
    let mut body = body.clone();
    if let request::Body::Raw { language, .. } = &mut body {
        *language = chosen;
    }
    body
}

impl Body {
    fn toolbar(&self, page: &Page, cx: &mut Context<RequestScreen>) -> AnyElement {
        let screen = cx.entity();
        let kind = Dropdown::new(
            "body-kind",
            Msg::BodyKind.text(cx),
            kinds(cx),
            Some(&page.request.body.kind()),
            move |kind: &BodyKind, _, cx| {
                screen.update(cx, |screen, cx| {
                    screen.change_body(|body| body.turned_into(*kind), cx);
                });
            },
        );
        let line = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .py(px(10.))
            .child(div().flex_1().min_w_0().child(kind));
        let line = match &page.request.body {
            request::Body::Raw { language, .. } => {
                let screen = cx.entity();
                let chosen = Dropdown::new(
                    "body-language",
                    Msg::BodyLanguage.text(cx),
                    languages(cx),
                    Some(language),
                    move |language: &RawLanguage, _, cx| {
                        screen.update(cx, |screen, cx| {
                            screen.change_body(|body| in_language(body, *language), cx);
                        });
                    },
                );
                let format = (*language == RawLanguage::Json).then(|| {
                    let screen = cx.entity();
                    Button::new("body-format", Msg::BodyFormat.text(cx)).on_click(
                        move |_, window, cx| {
                            screen.update(cx, |screen, cx| screen.format_body(window, cx));
                        },
                    )
                });
                line.child(div().flex_none().w(px(124.)).child(chosen))
                    .children(format)
            }
            request::Body::Urlencoded { .. } => line.children(self.urlencoded.switch(cx)),
            _ => line,
        };
        line.into_any_element()
    }

    fn content_type_line(
        &self,
        shown: &Shown<'_>,
        cx: &mut Context<RequestScreen>,
    ) -> Option<AnyElement> {
        if matches!(shown.page.request.body, request::Body::None { .. }) {
            return None;
        }
        let field = self
            .content_type
            .field(CONTENT_TYPE, shown.names)
            .hint(content_type_hint(shown.page, cx));
        let line = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .pb(px(10.))
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.5))
                    .text_color(tokens(cx).muted)
                    .child(words(CONTENT_TYPE)),
            )
            .child(div().flex_1().min_w_0().child(field));
        Some(line.into_any_element())
    }

    fn content(&self, shown: &Shown<'_>, cx: &mut Context<RequestScreen>) -> AnyElement {
        let page = shown.page;
        match &page.request.body {
            request::Body::None { .. } => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(tokens(cx).muted)
                .child(words(Msg::BodyNone.text(cx)))
                .into_any_element(),
            request::Body::FormData { .. } => {
                let table = self.form.element(shown.names, cx);
                forms::form_view(table, page, cx)
            }
            request::Body::Urlencoded { .. } => {
                let table = self
                    .urlencoded
                    .element(Msg::BodyUrlencoded, shown.names, cx);
                div()
                    .id("body-urlencoded-view")
                    .size_full()
                    .overflow_y_scroll()
                    .child(table)
                    .into_any_element()
            }
            request::Body::Raw { .. } => self.raw.view(shown.names, cx),
            request::Body::Binary { file, .. } => forms::binary_view(file, page, cx),
            request::Body::GraphQl(_) => {
                let schema = schema::line(page, cx);
                self.graphql.view(shown.names, schema, cx)
            }
        }
    }
}

impl RequestScreen {
    fn format_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.as_ref();
        if let Some(body) = editor.and_then(|editor| editor.sections.body()) {
            body.raw.format(window, cx);
        }
    }
}

impl Tab for Body {
    fn mark(page: &Page) -> Mark {
        dot_when(!matches!(page.request.body, request::Body::None { .. }))
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        let cleared = TakenOut::default();
        let urlencoded = forms::urlencoded_table(page, cx);
        follow_with_the_card(&urlencoded.table, window, cx);
        Self {
            content_type: TextBox::new(
                "body-content-type",
                typed_content_type,
                move |typed, request| with_content_type(typed, request, &cleared),
                page,
                window,
                cx,
            ),
            form: forms::FormTable::new(page, window, cx),
            urlencoded,
            raw: raw::Raw::new(page, window, cx),
            graphql: raw::GraphQlView::new(page, window, cx),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.content_type.follow(page, window, cx);
        match &page.request.body {
            request::Body::FormData { .. } => self.form.follow(page, window, cx),
            request::Body::Urlencoded { .. } => self.urlencoded.follow(page, window, cx),
            request::Body::Raw { .. } => self.raw.follow(page, window, cx),
            request::Body::GraphQl(_) => self.graphql.follow(page, window, cx),
            request::Body::None { .. } | request::Body::Binary { .. } => {}
        }
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        _: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let toolbar = self.toolbar(shown.page, cx);
        let content_type = self.content_type_line(&shown, cx);
        let content = self.content(&shown, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .child(toolbar)
            .children(content_type)
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    }
}
