use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Window, div, px};
use pirap_application::session::HeaderAbove;
use pirap_components::Mark;
use pirap_domain::{DocKind, DocPath};
use pirap_text::{Msg, digits};

use super::{GroupKind, hint};
use crate::screens::request::RequestScreen;
use crate::screens::request::card::follow_with_the_card;
use crate::screens::request::inputs::{EntryTable, head};
use crate::screens::request::model::{Page, RequestChange};
use crate::screens::request::sections::{Revealed, Shown, Tab, count_of};

pub(super) struct Headers {
    own: EntryTable,
    revealed: Revealed,
}

impl Tab for Headers {
    fn mark(page: &Page) -> Mark {
        count_of(&page.request.headers)
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        let own = EntryTable::new(
            "group-headers",
            Msg::HeadersTab,
            |request| &request.headers,
            |headers, _| RequestChange::Headers(headers),
            page,
            cx,
        );
        follow_with_the_card(&own.table, window, cx);
        Self {
            own,
            revealed: Revealed::default(),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.own.follow(page, window, cx);
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        const PLACE_OF_THE_TABLE: usize = 2;
        self.revealed
            .reveal(&self.own.table, PLACE_OF_THE_TABLE, window, cx);
        let about = match GroupKind::of(&shown.page.item.path) {
            Some(GroupKind::Folder) => Msg::GroupHeadersOfAFolder,
            Some(GroupKind::Collection) | None => Msg::GroupHeadersOfACollection,
        };
        let table = self.own.element(Msg::HeadersTab, shown.names, cx);
        let group = shown.page.group.as_ref();
        let above = group.map(|group| from_above(&group.around.headers_above));
        let above = above.into_iter().flatten();
        div()
            .id("group-headers-tab")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.revealed.scroll)
            .child(head(Msg::HeadersTab.text(cx), self.own.switch(cx)))
            .child(hint(&about, cx))
            .child(div().flex_none().child(table))
            .children(above.map(|message| line_below(&message, cx)))
            .into_any_element()
    }
}

fn line_below(message: &Msg, cx: &App) -> impl IntoElement + use<> {
    div().flex_none().pt(px(8.)).child(hint(message, cx))
}

fn from_above(headers: &[HeaderAbove]) -> Vec<Msg> {
    let mut levels: Vec<(&DocPath, Vec<&HeaderAbove>)> = Vec::new();
    for header in headers {
        match levels.last_mut() {
            Some((path, same)) if **path == header.path => same.push(header),
            _ => levels.push((&header.path, vec![header])),
        }
    }
    let levels = levels.into_iter();
    levels.map(|(path, from)| sentence(path, &from)).collect()
}

fn sentence(path: &DocPath, from: &[&HeaderAbove]) -> Msg {
    let count = digits(from.len() as u64);
    let names = from.iter().map(|header| header.name.as_str());
    let names = names.collect::<Vec<_>>().join(", ");
    match from.first() {
        Some(first) if path.kind() == DocKind::Folder => Msg::GroupHeadersFromAFolder {
            count,
            names,
            folder: first.title.clone(),
        },
        _ => Msg::GroupHeadersFromTheCollection { count, names },
    }
}
