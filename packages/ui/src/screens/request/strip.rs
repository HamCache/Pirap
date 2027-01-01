use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, FocusHandle, FontWeight, KeyDownEvent, MouseButton, Role, Window, div, px,
};
use pirap_application::session::RequestItem;
use pirap_components::{Choice, Dropdown, IconButton, Named as _, PopupSide, Press, dot, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::group::GroupKind;
use super::model::RequestCommand;
use super::{RequestScreen, method};

const TAB_WIDTH: f32 = 190.;
const NARROWEST_TAB: f32 = 92.;
const TAB_HEIGHT: f32 = 35.;

impl RequestScreen {
    fn focus_of_tab(&mut self, path: &DocPath, cx: &mut Context<Self>) -> FocusHandle {
        let known = self.tab_focus.entry(path.clone());
        known.or_insert_with(|| cx.focus_handle()).clone()
    }

    pub fn step_tab(&mut self, by: isize, cx: &mut Context<Self>) {
        let menu = &self.model.menu;
        let Some(active) = &menu.active else {
            return;
        };
        let now = menu.tabs.iter().position(|tab| tab.path == *active);
        let count = menu.tabs.len() as isize;
        let next = now.map(|now| (now as isize + by).rem_euclid(count) as usize);
        if let Some(next) = next.filter(|next| Some(*next) != now) {
            let path = menu.tabs[next].path.clone();
            self.send(RequestCommand::Show(path), cx);
        }
    }

    fn on_tab_key(
        &mut self,
        index: usize,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs = &self.model.menu.tabs;
        let last = tabs.len().saturating_sub(1);
        let next = match event.keystroke.key.as_str() {
            "right" if index == last => 0,
            "right" => index + 1,
            "left" if index == 0 => last,
            "left" => index - 1,
            "home" => 0,
            "end" => last,
            "delete" | "backspace" => {
                if let Some(tab) = tabs.get(index) {
                    let path = tab.path.clone();
                    self.send(RequestCommand::Close(path), cx);
                }
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        if let Some(path) = tabs.get(next).map(|tab| tab.path.clone()) {
            self.focus_of_tab(&path, cx).focus(window, cx);
            self.send(RequestCommand::Show(path), cx);
        }
        cx.stop_propagation();
    }

    fn tab(&mut self, index: usize, tab: &RequestItem, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let is_active = self.model.menu.active.as_ref() == Some(&tab.path);
        let is_preview = self.model.menu.preview.as_ref() == Some(&tab.path);
        let has_draft = tab.draft.is_some();
        let name = self.name(&tab.name, cx);
        let (method, spoken_name) = (method::short(&tab.method), name.to_string());
        let kind = GroupKind::of(&tab.path);
        let label = match (has_draft, is_preview) {
            (true, _) if kind.is_some() => Msg::GroupRowDraft { name: spoken_name }.text(cx),
            (false, true) if kind.is_some() => Msg::GroupTabPreview { name: spoken_name }.text(cx),
            (false, false) if kind.is_some() => name.clone(),
            (true, _) => Msg::RequestRowDraft {
                method,
                name: spoken_name,
            }
            .text(cx),
            (false, true) => Msg::RequestTabPreview {
                method,
                name: spoken_name,
            }
            .text(cx),
            (false, false) => Msg::RequestRow {
                method,
                name: spoken_name,
            }
            .text(cx),
        };
        let focus = self.focus_of_tab(&tab.path, cx);
        let (shown, closed) = (tab.path.clone(), tab.path.clone());
        let group = format!("tab-{index}");
        let press = Press::new(("tab", index), label)
            .role(Role::Tab)
            .aria_selected(is_active)
            .focus(&focus)
            .tab_stop(is_active)
            .ring_inside()
            .radius(9.)
            .w_full()
            .h_full()
            .pl(px(10.))
            .pr(px(28.))
            .gap(px(6.))
            .justify_start()
            .text_color(if is_active { tokens.ink } else { tokens.muted })
            .when(is_active, |tab| tab.font_weight(FontWeight::SEMIBOLD))
            .on_click(
                cx.listener(move |screen, event: &gpui_kit::ClickEvent, _, cx| {
                    let path = shown.clone();
                    let command = if event.click_count() > 1 {
                        RequestCommand::Keep(path)
                    } else {
                        RequestCommand::Show(path)
                    };
                    screen.send(command, cx);
                }),
            )
            .on_key_down(
                cx.listener(move |screen, event: &KeyDownEvent, window, cx| {
                    screen.on_tab_key(index, event, window, cx);
                }),
            )
            .child(match kind {
                Some(kind) => kind.icon(cx).into_any_element(),
                None => method::method(&tab.method, cx).into_any_element(),
            })
            .child(
                words(name.clone())
                    .flex_1()
                    .min_w_0()
                    .text_left()
                    .truncate()
                    .when(is_preview, |name| name.italic()),
            );
        let close_name = Msg::RequestCloseTab {
            name: name.to_string(),
        };
        let shows_close = is_active && !has_draft;
        let close = Press::new(("close-tab", index), close_name.text(cx))
            .tab_stop(false)
            .radius(6.)
            .size(px(25.))
            .when(!shows_close, |close| {
                close
                    .opacity(0.)
                    .group_hover(group.clone(), |style| style.opacity(1.))
            })
            .hover(|style| style.bg(tokens.tint))
            .on_click(cx.listener(move |screen, _, _, cx| {
                screen.send(RequestCommand::Close(closed.clone()), cx);
            }))
            .child(Icon::Close.sized(14.).text_color(tokens.muted));
        let draft = has_draft.then(|| {
            dot(cx)
                .absolute()
                .right(px(12.))
                .top(px(14.))
                .group_hover(group.clone(), |style| style.opacity(0.))
        });
        div()
            .id(("tab-frame", index))
            .test_support()
            .group(group)
            .relative()
            .h(px(TAB_HEIGHT))
            .w(px(TAB_WIDTH))
            .min_w(px(NARROWEST_TAB))
            .rounded_t(px(9.))
            .border_1()
            .border_b_0()
            .map(|frame| {
                if is_active {
                    frame
                        .flex_none()
                        .border_color(tokens.line)
                        .bg(tokens.panel)
                        .child(
                            div()
                                .absolute()
                                .top(px(-1.))
                                .left(px(10.))
                                .right(px(10.))
                                .h(px(2.))
                                .bg(tokens.accent),
                        )
                } else {
                    frame
                        .flex_shrink(1.)
                        .border_color(gpui_kit::transparent_black())
                        .hover(|style| style.bg(tokens.tab_hover))
                }
            })
            .child(press)
            .children(draft)
            .child(
                div()
                    .absolute()
                    .right(px(3.))
                    .top(px(5.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(close),
            )
            .into_any_element()
    }

    pub(super) fn strip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let tabs = self.model.menu.tabs.clone();
        let choices: Vec<Choice<DocPath>> = (tabs.iter())
            .map(|tab| {
                let name = self.name(&tab.name, cx);
                let about = match GroupKind::of(&tab.path) {
                    Some(kind) => kind.name().text(cx),
                    None => tab.method.clone().into(),
                };
                Choice::new(tab.path.clone(), name, about).shown_closed_as("")
            })
            .collect();
        let drawn: Vec<AnyElement> = (tabs.iter().enumerate())
            .map(|(index, tab)| self.tab(index, tab, cx))
            .collect();
        let screen = cx.entity();
        let pick = move |path: &DocPath, _: &mut Window, cx: &mut gpui_kit::App| {
            screen.update(cx, |screen, cx| {
                screen.send(RequestCommand::Show(path.clone()), cx);
            });
        };
        let count = digits(tabs.len() as u64);
        let label = Msg::RequestOpenTabs { count }.text(cx);
        let active = self.model.menu.active.clone();
        let all = Dropdown::new("all-tabs", label, choices, active.as_ref(), pick)
            .compact()
            .side(PopupSide::Right);
        div()
            .relative()
            .flex()
            .flex_none()
            .items_end()
            .gap(px(4.))
            .px(px(8.))
            .pt(px(6.))
            .bg(tokens.sunk)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(1.))
                    .bg(tokens.line),
            )
            .child(
                div()
                    .id("tabs")
                    .role(Role::TabList)
                    .named(Msg::RequestTabs.text(cx))
                    .flex()
                    .min_w_0()
                    .gap(px(2.))
                    .overflow_x_scroll()
                    .track_scroll(&self.tab_scroll)
                    .children(drawn),
            )
            .child(div().mb(px(3.)).child(
                IconButton::new("new-tab", Icon::Plus, Msg::RequestNewTab.text(cx)).on_click(
                    cx.listener(|screen, _, _, cx| screen.send(RequestCommand::Create, cx)),
                ),
            ))
            .child(div().flex_1())
            .child(div().flex_none().w(px(30.)).mb(px(5.)).child(all))
            .into_any_element()
    }
}
