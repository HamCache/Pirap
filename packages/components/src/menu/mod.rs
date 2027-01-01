use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, FocusHandle, FontWeight, KeyDownEvent, Keystroke,
    Modifiers, Pixels, Role, SharedString, Window, black, div, px, relative,
};
use pirap_themes::tokens;

use crate::LeavePopup;
use crate::{Named as _, POPUP_CONTEXT, PopupSide, popup, words};

const MIN_WIDTH: f32 = 216.;
const MAX_WIDTH: f32 = 290.;
const MAX_HEIGHT: f32 = 420.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuTone {
    Plain,
    Danger,
}

#[derive(Debug, Clone)]
pub struct MenuItem {
    pub id: SharedString,
    pub title: SharedString,
    pub about: Option<SharedString>,
    pub tone: MenuTone,
    pub is_disabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuKeys {
    pub shown: &'static str,
    pub held: Modifiers,
    pub key: &'static str,
}

impl MenuKeys {
    fn are_pressed(self, pressed: &Keystroke) -> bool {
        self.key == pressed.key && self.held == pressed.modifiers
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuEvent {
    Highlight(usize),
    Pick(usize),
    Close,
}

type OnEvent = Rc<dyn Fn(MenuEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct ContextMenu {
    label: SharedString,
    note: Option<SharedString>,
    items: Vec<MenuItem>,
    keys: BTreeMap<usize, MenuKeys>,
    groups: BTreeSet<usize>,
    highlighted: usize,
    place: (Bounds<Pixels>, PopupSide),
    focus: FocusHandle,
    on_event: OnEvent,
}

impl ContextMenu {
    pub fn new(
        label: impl Into<SharedString>,
        items: Vec<MenuItem>,
        highlighted: usize,
        place: (Bounds<Pixels>, PopupSide),
        focus: &FocusHandle,
        on_event: impl Fn(MenuEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            note: None,
            items,
            keys: BTreeMap::new(),
            groups: BTreeSet::new(),
            highlighted,
            place,
            focus: focus.clone(),
            on_event: Rc::new(on_event),
        }
    }

    pub fn note(mut self, note: Option<SharedString>) -> Self {
        self.note = note;
        self
    }

    pub fn keys(mut self, item: usize, keys: MenuKeys) -> Self {
        self.keys.insert(item, keys);
        self
    }

    pub fn group_from(mut self, item: usize) -> Self {
        self.groups.insert(item);
        self
    }

    fn item(&self, index: usize, item: &MenuItem, is_marked: bool, cx: &App) -> AnyElement {
        let tokens = tokens(cx);
        let ink = match (item.is_disabled, item.tone) {
            (true, _) => tokens.muted,
            (false, MenuTone::Danger) => tokens.red,
            (false, MenuTone::Plain) => tokens.ink,
        };
        let label = match &item.about {
            Some(about) => format!("{}: {about}", item.title).into(),
            None => item.title.clone(),
        };
        let pick = self.on_event.clone();
        let keys = self.keys.get(&index).map(|keys| keys.shown);
        let title = words(item.title.clone()).text_color(ink);
        div()
            .id(item.id.clone())
            .test_support()
            .role(Role::MenuItem)
            .named(label)
            .px(px(8.))
            .py(px(4.))
            .rounded(px(7.))
            .border_2()
            .border_color(gpui_kit::transparent_black())
            .when(is_marked, |item| {
                item.bg(tokens.tint).border_color(tokens.accent)
            })
            .when(item.is_disabled, |item| item.opacity(0.65))
            .when(!item.is_disabled, |item| {
                item.cursor_pointer()
                    .hover(|style| style.bg(tokens.tint))
                    .on_click(move |_, window, cx| pick(MenuEvent::Pick(index), window, cx))
            })
            .map(|item| match keys {
                Some(keys) => item.aria_keyshortcuts(keys).child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(20.))
                        .child(title)
                        .child(words(keys).text_color(tokens.muted)),
                ),
                None => item.child(title),
            })
            .children(item.about.clone().map(|about| {
                words(about)
                    .text_size(px(11.5))
                    .line_height(relative(1.4))
                    .text_color(tokens.muted)
            }))
            .into_any_element()
    }
}

impl RenderOnce for ContextMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let by_keyboard = window.last_input_was_keyboard();
        let last = self.items.len().saturating_sub(1);
        let mut rows = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            let starts_a_group = item.tone == MenuTone::Danger || self.groups.contains(&index);
            if index > 0 && starts_a_group {
                rows.push(
                    div()
                        .h(px(1.))
                        .mx(px(8.))
                        .my(px(5.))
                        .bg(tokens.line)
                        .into_any_element(),
                );
            }
            let is_marked = by_keyboard && index == self.highlighted;
            rows.push(self.item(index, item, is_marked, cx));
        }
        let on_key = {
            let (now, tell) = (self.highlighted, self.on_event.clone());
            let is_open: Vec<bool> = self.items.iter().map(|item| !item.is_disabled).collect();
            let keys = self.keys.clone();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let mut shown = keys.iter();
                if let Some((item, _)) = shown.find(|(_, keys)| keys.are_pressed(&event.keystroke))
                {
                    cx.stop_propagation();
                    window.prevent_default();
                    if is_open.get(*item) == Some(&true) {
                        tell(MenuEvent::Pick(*item), window, cx);
                    }
                    return;
                }
                let told = match event.keystroke.key.as_str() {
                    "down" if now == last => MenuEvent::Highlight(0),
                    "down" => MenuEvent::Highlight(now + 1),
                    "up" if now == 0 => MenuEvent::Highlight(last),
                    "up" => MenuEvent::Highlight(now - 1),
                    "home" => MenuEvent::Highlight(0),
                    "end" => MenuEvent::Highlight(last),
                    "enter" | "space" if is_open.get(now) == Some(&true) => MenuEvent::Pick(now),
                    "escape" => MenuEvent::Close,
                    _ => return,
                };
                cx.stop_propagation();
                window.prevent_default();
                tell(told, window, cx);
            }
        };
        let leave = self.on_event.clone();
        let content = div()
            .id("menu")
            .test_support()
            .role(Role::Menu)
            .named(self.label)
            .track_focus(&self.focus)
            .key_context(POPUP_CONTEXT)
            .on_action(move |_: &LeavePopup, window, cx| leave(MenuEvent::Close, window, cx))
            .on_key_down(on_key)
            .min_w(px(MIN_WIDTH))
            .max_w(px(MAX_WIDTH))
            .max_h(px(MAX_HEIGHT).min(window.viewport_size().height - px(24.)))
            .overflow_y_scroll()
            .p(px(5.))
            .rounded(px(11.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.popover)
            .text_color(tokens.ink)
            .shadow(vec![
                BoxShadow::new(px(0.), px(14.), black().opacity(0.28)).blur_radius(px(40.)),
            ])
            .children(self.note.map(|note| {
                words(note)
                    .px(px(10.))
                    .pt(px(5.))
                    .pb(px(6.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.muted)
            }))
            .children(rows);
        let (trigger, side) = self.place;
        let close = self.on_event;
        popup(trigger, side, content, move |window, cx| {
            close(MenuEvent::Close, window, cx);
        })
    }
}
