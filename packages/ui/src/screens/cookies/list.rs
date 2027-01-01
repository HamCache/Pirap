use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, FontWeight, Role, SharedString, Window, div, px};
use pirap_application::session::{
    CookieGroup, CookieList, CookiePlace, CookieScope, DeletedCookies,
};
use pirap_components::{
    Button, ButtonKind, Columns, Field, IconButton, ModalFocus, Named as _, Press, Track, code,
    words,
};
use pirap_domain::Cookie;
use pirap_icons::Icon;
use pirap_text::{Moment, Msg, digits};
use pirap_themes::tokens;

use super::CookiePanel;
use crate::screens::cookies::model::CookieView;

const DOTS: &str = "••••••••";
const SEARCH_WIDTH: f32 = 260.;

const COLUMNS: Columns<6> = Columns {
    tracks: [
        Track::Fixed(142.),
        Track::Share(1.),
        Track::Fixed(80.),
        Track::Fixed(150.),
        Track::Fixed(138.),
        Track::Fixed(64.),
    ],
    padding: 20.,
    gap: 8.,
};

impl CookiePanel {
    pub(super) fn list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(focus) = &self.focus else {
            return div().into_any_element();
        };
        let body = div().flex().flex_col().flex_1().min_h_0();
        match &self.model.view {
            CookieView::Loading => body
                .child(self.toolbar(focus, false, cx))
                .child(note(Msg::CommonLoading.text(cx), cx))
                .into_any_element(),
            CookieView::Unreadable(why) => body
                .child(
                    note(why.clone(), cx)
                        .id("cookies-trouble")
                        .role(Role::Alert)
                        .named(why.clone())
                        .text_color(tokens(cx).red),
                )
                .into_any_element(),
            CookieView::Ready(list) => {
                let deleted = list.deleted.as_ref().map(|deleted| undo_line(deleted, cx));
                let body = if list.count == 0 {
                    body.children(deleted).child(empty(focus, cx))
                } else {
                    body.child(self.toolbar(focus, true, cx))
                        .children(deleted)
                        .child(self.domains(list, window, cx))
                };
                body.child(note(Msg::CookiesShared.text(cx), cx).text_size(px(12.)))
                    .into_any_element()
            }
        }
    }

    fn toolbar(&self, focus: &ModalFocus, has_cookies: bool, cx: &mut Context<Self>) -> Div {
        let delete_all = has_cookies.then(|| {
            Button::new("cookies-delete-all", Msg::CookiesDeleteAll.text(cx))
                .kind(ButtonKind::Danger)
                .on_click(cx.listener(|panel, click, window, cx| {
                    panel.delete(CookieScope::All, click, window, cx);
                }))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(20.))
            .pb(px(12.))
            .child(
                Field::new("cookies-search", Msg::CookiesSearch.text(cx), &self.search)
                    .w(px(SEARCH_WIDTH))
                    .min_w_0(),
            )
            .child(div().flex_1())
            .children(delete_all)
            .child(add_button(focus, cx))
    }

    fn domains(&self, list: &CookieList, _: &Window, cx: &mut Context<Self>) -> AnyElement {
        let sought = self.search.read(cx).value();
        let groups = list.matching(&sought);
        if groups.is_empty() {
            return note(Msg::CookiesNothingFound.text(cx), cx).into_any_element();
        }
        let sections: Vec<AnyElement> = groups
            .iter()
            .enumerate()
            .map(|(index, group)| self.domain(index, group, cx))
            .collect();
        div()
            .id("cookie-list")
            .test_support()
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(sections)
            .into_any_element()
    }

    fn domain(&self, index: usize, group: &CookieGroup, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let domain = group.domain.clone();
        let here = domain.clone();
        let add_here = link(
            ("cookie-add-here", index),
            Msg::CookiesAddHere.text(cx),
            format!("{}: {domain}", Msg::CookiesAddHere.text(cx)),
            cx,
        )
        .on_click(cx.listener(move |panel, _, window, cx| panel.add(&here, window, cx)));
        let gone = domain.clone();
        let delete_domain = link(
            ("cookie-delete-domain", index),
            Msg::CookiesDeleteDomain.text(cx),
            format!("{}: {domain}", Msg::CookiesDeleteDomain.text(cx)),
            cx,
        )
        .on_click(cx.listener(move |panel, click, window, cx| {
            panel.delete(CookieScope::Domain(gone.clone()), click, window, cx);
        }));
        let heading = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(20.))
            .py(px(6.))
            .border_t_1()
            .border_color(tokens.line)
            .bg(tokens.sunk)
            .child(
                words(domain.clone())
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::BOLD),
            )
            .child(words(digits(group.cookies.len() as u64)).text_color(tokens.muted))
            .child(div().flex_1())
            .child(add_here)
            .child(delete_domain);
        let labels = [
            Msg::CookiesName,
            Msg::CookiesValue,
            Msg::CookiesPath,
            Msg::CookiesExpires,
            Msg::CookiesFlags,
            Msg::CookiesActions,
        ]
        .map(|label| label.text(cx));
        let mut shown = labels.clone();
        shown[5] = SharedString::default();
        let rows: Vec<AnyElement> = group
            .cookies
            .iter()
            .enumerate()
            .map(|(row, cookie)| self.row(index * 10_000 + row, cookie, cx))
            .collect();
        div()
            .id(("cookie-domain", index))
            .role(Role::Table)
            .named(domain)
            .flex()
            .flex_col()
            .flex_none()
            .child(heading)
            .child(COLUMNS.header(shown, 30., cx))
            .children(rows)
            .into_any_element()
    }

    fn row(&self, id: usize, cookie: &Cookie, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let place = CookiePlace::of(cookie);
        let name = cookie.name.clone();
        let is_revealed = self.revealed.contains(&place);
        let value: SharedString = if is_revealed {
            cookie.value.expose().to_owned().into()
        } else {
            DOTS.into()
        };
        let eye = {
            let place = place.clone();
            let label = Msg::CookiesShowValueOf { name: name.clone() };
            IconButton::new(("cookie-eye", id), Icon::Eye, label.text(cx))
                .small()
                .on(is_revealed)
                .on_click(cx.listener(move |panel, _, _, cx| panel.reveal(place.clone(), cx)))
        };
        let edit = {
            let cookie = cookie.clone();
            let label = Msg::CookiesEditOf { name: name.clone() };
            IconButton::new(("cookie-edit", id), Icon::Pencil, label.text(cx))
                .small()
                .on_click(cx.listener(move |panel, _, window, cx| {
                    panel.change(&cookie, window, cx);
                }))
        };
        let delete = {
            let label = Msg::CookiesDeleteOf { name: name.clone() };
            IconButton::new(("cookie-delete", id), Icon::Trash, label.text(cx))
                .small()
                .on_click(cx.listener(move |panel, click, window, cx| {
                    panel.delete(CookieScope::One(place.clone()), click, window, cx);
                }))
        };
        let expires = match cookie.expires {
            Some(at) => {
                let at = Moment::new(at, cx);
                format!("{} {}", at.date(cx), at.hour_and_minute()).into()
            }
            None => Msg::CookiesNotSet.text(cx),
        };
        let flags = [
            cookie.is_secure.then_some("Secure"),
            cookie.is_http_only.then_some("HttpOnly"),
        ];
        COLUMNS
            .row()
            .id(("cookie-row", id))
            .role(Role::Row)
            .min_h(px(40.))
            .py(px(4.))
            .border_t_1()
            .border_color(tokens.line)
            .text_size(px(12.5))
            .child(cell(0, ("cookie-name", id), name.clone().into()).child(code(name).truncate()))
            .child(
                cell(1, ("cookie-value", id), value.clone())
                    .gap(px(6.))
                    .child(code(value).min_w_0())
                    .child(eye),
            )
            .child(
                cell(2, ("cookie-path", id), cookie.path.clone().into())
                    .child(code(cookie.path.clone()).truncate()),
            )
            .child(cell(3, ("cookie-expires", id), expires.clone()).child(words(expires)))
            .child(
                COLUMNS
                    .cell(4)
                    .gap(px(5.))
                    .children(flags.into_iter().flatten().map(|name| flag(name, cx))),
            )
            .child(COLUMNS.cell(5).gap(px(4.)).child(edit).child(delete))
            .into_any_element()
    }
}

fn flag(name: &'static str, cx: &App) -> Div {
    let tokens = tokens(cx);
    div()
        .flex_none()
        .px(px(7.))
        .py(px(1.))
        .rounded_full()
        .border_1()
        .border_color(tokens.line)
        .text_size(px(11.))
        .text_color(tokens.muted)
        .child(words(name))
}

fn cell(
    column: usize,
    id: (&'static str, usize),
    text: SharedString,
) -> impl IntoElement + ParentElement + Styled {
    COLUMNS
        .cell(column)
        .id(id)
        .test_support()
        .role(Role::Cell)
        .named(text)
}

fn note(text: SharedString, cx: &App) -> Div {
    let tokens = tokens(cx);
    div()
        .flex_none()
        .px(px(20.))
        .py(px(10.))
        .border_t_1()
        .border_color(tokens.line)
        .text_color(tokens.muted)
        .child(words(text))
}

fn link(
    id: (&'static str, usize),
    text: SharedString,
    label: impl Into<SharedString>,
    cx: &App,
) -> Press {
    Press::new(id, label)
        .radius(5.)
        .flex_none()
        .min_h(px(24.))
        .px(px(4.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tokens(cx).accent)
        .child(words(text))
}

fn add_button(focus: &ModalFocus, cx: &mut Context<CookiePanel>) -> Button {
    Button::new("cookie-add", Msg::CookiesAdd.text(cx))
        .primary()
        .icon(Icon::Plus)
        .safe(focus)
        .on_click(cx.listener(|panel, _, window, cx| panel.add("", window, cx)))
}

fn undo_line(deleted: &DeletedCookies, cx: &mut Context<CookiePanel>) -> AnyElement {
    let count = deleted.count.to_string();
    let said = match &deleted.domain {
        Some(domain) => Msg::CookiesDeletedFrom {
            count,
            domain: domain.clone(),
        },
        None => Msg::CookiesDeletedAll { count },
    }
    .text(cx);
    let undo = link(
        ("cookie-undo", 0),
        Msg::CookiesUndo.text(cx),
        Msg::CookiesUndo.text(cx),
        cx,
    )
    .on_click(cx.listener(|panel, _, window, cx| panel.undo(window, cx)));
    let tokens = tokens(cx);
    div()
        .id("cookie-deleted")
        .test_support()
        .role(Role::Status)
        .named(said.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .mx(px(20.))
        .mb(px(12.))
        .px(px(12.))
        .py(px(5.))
        .rounded(px(8.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.sunk)
        .child(words(said))
        .child(undo)
        .into_any_element()
}

fn empty(focus: &ModalFocus, cx: &mut Context<CookiePanel>) -> AnyElement {
    let add = add_button(focus, cx);
    let tokens = tokens(cx);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(20.))
        .pt(px(26.))
        .pb(px(34.))
        .border_t_1()
        .border_color(tokens.line)
        .text_center()
        .child(Icon::Cookie.sized(34.).text_color(tokens.muted))
        .child(words(Msg::CookiesEmpty.text(cx)).font_weight(FontWeight::BOLD))
        .child(
            words(Msg::CookiesEmptyAbout.text(cx))
                .max_w(px(420.))
                .text_color(tokens.muted),
        )
        .child(div().mt(px(8.)).child(add))
        .into_any_element()
}
