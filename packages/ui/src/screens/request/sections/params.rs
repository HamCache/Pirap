use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use pirap_components::{Columns, Mark, Track, VariableField, code, rich};
use pirap_domain::HeaderEntry;
use pirap_domain::request::Request;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::{Revealed, Shown, Tab, count_of};
use crate::screens::request::RequestScreen;
use crate::screens::request::card::follow_with_the_card;
use crate::screens::request::inputs::{EntryTable, TextBox, head};
use crate::screens::request::model::{Page, RequestChange};

const VARIABLES: Columns<3> = Columns {
    tracks: [Track::Share(110.), Track::Share(150.), Track::Share(150.)],
    padding: 16.,
    gap: 8.,
};
const NAMES: f32 = 32.;
const ROW: f32 = 38.;

struct PathVariable {
    name: String,
    value: TextBox,
    about: TextBox,
}

pub(super) struct Params {
    query: EntryTable,
    path: Vec<PathVariable>,
    revealed: Revealed,
}

fn text_of(name: &str, field: fn(&HeaderEntry) -> &String) -> impl Fn(&Request) -> String + use<> {
    let name = name.to_owned();
    move |request| {
        let mut rows = request.path_variables.iter();
        let row = rows.find(|row| row.name == name);
        row.map(|row| field(row).clone()).unwrap_or_default()
    }
}

fn change_of(
    name: &str,
    field: fn(&mut HeaderEntry) -> &mut String,
) -> impl Fn(&str, &Request) -> Option<RequestChange> + use<> {
    let name = name.to_owned();
    move |typed, request| {
        let mut rows = request.path_variables.clone();
        let row = rows.iter_mut().find(|row| row.name == name)?;
        typed.clone_into(field(row));
        Some(RequestChange::PathVariables(rows))
    }
}

impl PathVariable {
    fn new(name: &str, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            name: name.to_owned(),
            value: TextBox::new(
                format!("path-value-{name}"),
                text_of(name, |row| &row.value),
                change_of(name, |row| &mut row.value),
                page,
                window,
                cx,
            ),
            about: TextBox::new(
                format!("path-about-{name}"),
                text_of(name, |row| &row.description),
                change_of(name, |row| &mut row.description),
                page,
                window,
                cx,
            ),
        }
    }
}

fn path_variables(
    page: &Page,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) -> Vec<PathVariable> {
    let rows = page.request.path_variables.iter();
    rows.map(|row| PathVariable::new(&row.name, page, window, cx))
        .collect()
}

impl Params {
    pub(super) fn point_at(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) {
        self.query.point_at_description(row, window, cx);
    }
}

impl Tab for Params {
    fn mark(page: &Page) -> Mark {
        count_of(&page.request.params)
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        let query = EntryTable::new(
            "query-params",
            Msg::ParamsQuery,
            |request| &request.params,
            |params, _| RequestChange::Params(params),
            page,
            cx,
        );
        follow_with_the_card(&query.table, window, cx);
        Self {
            query,
            path: path_variables(page, window, cx),
            revealed: Revealed::default(),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.query.follow(page, window, cx);
        let names = page.request.path_variables.iter().map(|row| &row.name);
        if names.eq(self.path.iter().map(|variable| &variable.name)) {
            for variable in &mut self.path {
                variable.value.follow(page, window, cx);
                variable.about.follow(page, window, cx);
            }
        } else {
            self.path = path_variables(page, window, cx);
        }
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let (line, muted) = (tokens(cx).line, tokens(cx).muted);
        let query = self.query.element(Msg::ParamsQuery, shown.names, cx);
        let cell =
            |column: usize, field: VariableField| VARIABLES.cell(column).child(field.in_a_cell());
        let path = self.path.iter().map(|variable| {
            let name = variable.name.clone();
            let value = Msg::ParamsPathValue { name: name.clone() }.text(cx);
            let about = Msg::ParamsPathAbout { name: name.clone() }.text(cx);
            VARIABLES
                .row()
                .h(px(ROW))
                .border_b_1()
                .border_color(line)
                .child(VARIABLES.cell(0).child(code(format!(":{name}")).truncate()))
                .child(cell(
                    1,
                    variable
                        .value
                        .field(value, shown.names)
                        .hint(Msg::TableTypeValue.text(cx)),
                ))
                .child(cell(
                    2,
                    variable
                        .about
                        .field(about, shown.names)
                        .words()
                        .hint(Msg::TableAbout.text(cx)),
                ))
        });
        let path: Vec<_> = path.collect();
        let titles = [Msg::TableKey, Msg::TableValue, Msg::TableAbout].map(|name| name.text(cx));
        let path = if path.is_empty() {
            let nothing = div()
                .px(px(16.))
                .text_color(muted)
                .child(rich(&Msg::ParamsPathNone, cx));
            vec![nothing.into_any_element()]
        } else {
            let header = VARIABLES
                .header(titles, NAMES, cx)
                .bg(gpui_kit::transparent_black());
            let rows = path.into_iter().map(IntoElement::into_any_element);
            [header.into_any_element()]
                .into_iter()
                .chain(rows)
                .collect()
        };
        let mut rows = vec![
            head(Msg::ParamsQuery.text(cx), self.query.switch(cx)).into_any_element(),
            query.into_any_element(),
            head(Msg::ParamsPath.text(cx), []).into_any_element(),
        ];
        rows.extend(path);
        let rows = self
            .revealed
            .around((&self.query.table, 1), rows, window, cx);
        div()
            .id("params")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.revealed.scroll)
            .children(rows)
            .child(div().flex_none().h(px(16.)))
            .test_support()
            .into_any_element()
    }
}
