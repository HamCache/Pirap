use gpui_kit::component::input::{Escape, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, Role, SharedString, Subscription, Window, div, px,
};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::text::CodeText;
use crate::{Field, IconButton, Named as _, words};

const MOST_ON_A_LINE: usize = 20_000;
const MOST_TAKEN: usize = 200;

pub(super) struct Find {
    pub(super) query: Entity<InputState>,
    has_too_many: bool,
    _typing: Subscription,
}

impl CodeText {
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        let selected = state.selected_text().to_string();
        let taken = is_worth_finding(&selected).then_some(selected);
        let wanted = match &self.find {
            Some(_) => taken,
            None => Some(taken.unwrap_or_else(|| state.search_session().query.clone())),
        };
        let query = match &self.find {
            Some(find) => find.query.clone(),
            None => {
                let query = cx.new(|cx| InputState::new(window, cx));
                let typing = cx.subscribe(&query, |text, _, event, cx| match event {
                    InputEvent::Change => text.look_for(cx),
                    InputEvent::PressEnter { shift, .. } => text.find_next(!shift, cx),
                    InputEvent::Focus | InputEvent::Blur => {}
                });
                self.find = Some(Find {
                    query: query.clone(),
                    has_too_many: false,
                    _typing: typing,
                });
                query
            }
        };
        query.update(cx, |query, cx| {
            if let Some(wanted) = wanted {
                query.set_value(wanted, window, cx);
            }
            query.select_all(window, cx);
            query.focus(window, cx);
        });
        self.look_for(cx);
    }

    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            self.state.update(cx, |state, cx| {
                state.close_search(cx);
                state.focus(window, cx);
            });
            cx.notify();
        }
    }

    pub fn look_for_text(
        &mut self,
        wanted: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(find) = &self.find {
            let wanted = wanted.into();
            find.query
                .update(cx, |query, cx| query.set_value(wanted, window, cx));
            self.look_for(cx);
        }
    }

    pub fn is_finding(&self) -> bool {
        self.find.is_some()
    }

    pub fn find_next(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| {
            if forward {
                state.next_search_match(cx);
            } else {
                state.previous_search_match(cx);
            }
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn look_for(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let query = find.query.read(cx).value();
        let text = self.state.read(cx).text();
        find.has_too_many = is_crowded(text.chunks(), &query);
        let query = if find.has_too_many {
            SharedString::default()
        } else {
            query
        };
        self.state
            .update(cx, |state, cx| state.set_search_query(query, true, cx));
        cx.notify();
    }

    pub(super) fn check_the_limit_of_find(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &self.find else { return };
        let query = find.query.read(cx).value();
        let text = self.state.read(cx).text();
        if is_crowded(text.chunks(), &query) != find.has_too_many {
            self.look_for(cx);
        }
    }

    pub(super) fn forget_what_was_found(&mut self, cx: &mut Context<Self>) {
        if self.find.is_some() {
            self.state
                .update(cx, |state, cx| state.set_search_query("", true, cx));
        }
    }

    fn found(&self, cx: &App) -> SharedString {
        if self.find.as_ref().is_some_and(|find| find.has_too_many) {
            return Msg::CodeFoundTooMany.text(cx);
        }
        let session = self.state.read(cx).search_session();
        if session.query.is_empty() {
            return SharedString::default();
        }
        match session.matcher.current() {
            Some(current) => Msg::CodeFound {
                number: (current + 1).to_string(),
                total: session.matcher.len().to_string(),
            }
            .text(cx),
            None => Msg::CodeNotFound.text(cx),
        }
    }
}

fn is_worth_finding(selected: &str) -> bool {
    !selected.is_empty() && !selected.contains('\n') && selected.chars().nth(MOST_TAKEN).is_none()
}

fn is_crowded<'a>(chunks: impl Iterator<Item = &'a str>, query: &str) -> bool {
    let query = query.as_bytes();
    let Some(first) = query.first() else {
        return false;
    };
    let mut on_this_line = 0;
    for chunk in chunks.map(str::as_bytes) {
        for (at, byte) in chunk.iter().enumerate() {
            if *byte == b'\n' {
                on_this_line = 0;
            } else if byte.eq_ignore_ascii_case(first)
                && chunk[at..]
                    .get(..query.len())
                    .is_some_and(|found| found.eq_ignore_ascii_case(query))
            {
                on_this_line += 1;
                if on_this_line > MOST_ON_A_LINE {
                    return true;
                }
            }
        }
    }
    false
}

pub(super) fn find_bar(id: &SharedString, text: &Entity<CodeText>, cx: &App) -> Option<AnyElement> {
    let code = text.read(cx);
    let query = &code.find.as_ref()?.query;
    let tokens = tokens(cx);
    let found = code.found(cx);
    let has_none = code.state.read(cx).search_session().matcher.is_empty();
    let part = |name: &str| SharedString::from(format!("{id}-{name}"));
    let (closing, escaping) = (text.clone(), text.clone());
    let step = |name: &'static str, icon: Icon, label: Msg, forward: bool| {
        let text = text.clone();
        IconButton::new(part(name), icon, label.text(cx))
            .small()
            .disabled(has_none)
            .on_click(move |_, _, cx| text.update(cx, |text, cx| text.find_next(forward, cx)))
    };
    let bar = div()
        .id(part("find"))
        .role(Role::Search)
        .named(Msg::CodeFind.text(cx))
        .capture_action(move |_: &Escape, window, cx| {
            escaping.update(cx, |text, cx| text.close_find(window, cx));
            cx.stop_propagation();
        })
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .px(px(12.))
        .py(px(6.))
        .border_b_1()
        .border_color(tokens.line)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .max_w(px(280.))
                .child(Field::new(part("query"), Msg::CodeFind.text(cx), query).code()),
        )
        .child(
            words(found)
                .flex_none()
                .min_w(px(72.))
                .px(px(6.))
                .text_size(px(12.))
                .text_color(tokens.muted),
        )
        .child(step(
            "previous",
            Icon::ChevronUp,
            Msg::CodeFindPrevious,
            false,
        ))
        .child(step("next", Icon::Chevron, Msg::CodeFindNext, true))
        .child(
            IconButton::new(part("close"), Icon::Close, Msg::CodeFindClose.text(cx))
                .small()
                .on_click(move |_, window, cx| {
                    closing.update(cx, |text, cx| text.close_find(window, cx));
                }),
        );
    Some(bar.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_line_with_very_many_results_is_crowded() {
        let many = "Or ".repeat(MOST_ON_A_LINE + 1);
        let in_lines = "or\n".repeat(MOST_ON_A_LINE + 1);
        assert!(is_crowded([many.as_str()].into_iter(), "oR"));
        assert!(!is_crowded([many.as_str()].into_iter(), "x"));
        assert!(!is_crowded([many.as_str()].into_iter(), ""));
        assert!(!is_crowded([in_lines.as_str()].into_iter(), "or"));
        assert!(!is_crowded([&many[3..]].into_iter(), "or"));
    }
}
