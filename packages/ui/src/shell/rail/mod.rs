mod hold;
pub(crate) mod states;

use std::time::{Duration, Instant};

use gpui_kit::base::{ElementExt as _, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Context, CursorStyle, Entity, FocusHandle,
    FontWeight, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Role, Size, Subscription, Window, black, canvas, deferred, div,
    linear_color_stop, linear_gradient, point, px,
};
use pirap_components::{
    ContextMenu, MenuEvent, MenuItem, MenuKeys, MenuTone, Named as _, PopupSide, Press, menu_badge,
    spoken, when_a_modal_opens, words,
};
use pirap_domain::{MenuOrder, RailMenu};
use pirap_text::{Language, Msg, digits, language};
use pirap_themes::tokens;

use crate::actions::{About, OpenSettings, ShowMenuAt};
use crate::shared::{Command, Menu, Outbox};
use hold::{Hold, Lifted, Slots, Stage, gap_at, place_in};

pub const RAIL_WIDTH: f32 = 84.;
const RADIUS: f32 = 10.;
const SLIDES_FOR: Duration = Duration::from_millis(160);

pub struct Rail {
    outbox: Outbox,
    order: MenuOrder,
    focus: [FocusHandle; RailMenu::ALL.len()],
    slots: Slots,
    hold: Option<Hold>,
    menu: Option<OpenMenu>,
    said: Option<(Said, &'static Language)>,
    slide: Option<Slide>,
    _modals: Subscription,
}

struct OpenMenu {
    of: RailMenu,
    highlighted: usize,
    focus: FocusHandle,
}

#[derive(Debug, Clone, Copy)]
enum Said {
    Moved(RailMenu, usize),
    Reset,
}

struct Slide {
    before: MenuOrder,
    lifted: Option<(RailMenu, Pixels)>,
    since: Instant,
}

#[derive(Debug, Clone, Copy)]
enum Arrange {
    Up,
    Down,
    Reset,
}

impl Arrange {
    const ALL: [Self; 3] = [Self::Up, Self::Down, Self::Reset];

    fn id(self) -> &'static str {
        match self {
            Self::Up => "menu-move-up",
            Self::Down => "menu-move-down",
            Self::Reset => "menu-reset-order",
        }
    }

    fn title(self) -> Msg {
        match self {
            Self::Up => Msg::RailMoveUp,
            Self::Down => Msg::RailMoveDown,
            Self::Reset => Msg::RailReset,
        }
    }
}

impl Said {
    fn message(self, cx: &App) -> Msg {
        match self {
            Self::Moved(menu, place) => Msg::RailMoved {
                menu: Menu::from(menu).name().text(cx).to_string(),
                place: digits(place as u64 + 1),
                total: digits(RailMenu::ALL.len() as u64),
            },
            Self::Reset => Msg::RailWasReset,
        }
    }
}

impl Rail {
    pub fn new(outbox: Outbox, order: MenuOrder, cx: &mut Context<Self>) -> Self {
        Self {
            outbox,
            order,
            focus: std::array::from_fn(|_| cx.focus_handle()),
            slots: Slots::default(),
            hold: None,
            menu: None,
            said: None,
            slide: None,
            _modals: when_a_modal_opens(cx, Self::be_still),
        }
    }

    pub fn order(&self) -> MenuOrder {
        self.order
    }

    pub fn set_order(&mut self, order: MenuOrder, cx: &mut Context<Self>) {
        if self.order != order {
            self.order = order;
            self.be_still(cx);
        }
    }

    pub fn be_still(&mut self, cx: &mut Context<Self>) {
        self.let_go();
        self.menu = None;
        self.said = None;
        self.slide = None;
        cx.notify();
    }

    fn focus_of(&self, menu: RailMenu) -> &FocusHandle {
        &self.focus[menu as usize]
    }

    fn lifted(&self) -> Option<(RailMenu, &Lifted)> {
        let hold = self.hold.as_ref()?;
        hold.lifted().map(|lifted| (hold.menu, lifted))
    }

    fn arrange(
        &mut self,
        order: MenuOrder,
        lifted: Option<(RailMenu, Pixels)>,
        said: Said,
        cx: &mut Context<Self>,
    ) {
        self.said = Some((said, language(cx)));
        if self.order != order {
            self.slide = (!cx.reduce_motion()).then(|| Slide {
                before: self.order,
                lifted,
                since: cx.background_executor().now(),
            });
            self.order = order;
            self.outbox.send(Command::ArrangeMenus(order), cx);
        }
        cx.notify();
    }

    fn step(&mut self, menu: RailMenu, by: isize, cx: &mut Context<Self>) {
        let place = self.order.place_of(menu).checked_add_signed(by);
        let place = place.filter(|place| *place < RailMenu::ALL.len());
        if let Some(place) = place.filter(|_| self.lifted().is_none()) {
            let order = self.order.moved(menu, place);
            self.arrange(order, None, Said::Moved(menu, place), cx);
        }
    }

    fn press(&mut self, menu: RailMenu, at: Point<Pixels>) {
        self.hold = Some(Hold {
            menu,
            from: at,
            stage: Stage::Pressed,
        });
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(hold) = &mut self.hold else { return };
        if matches!(hold.stage, Stage::Over) {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.let_go();
            cx.notify();
            return;
        }
        if matches!(hold.stage, Stage::Pressed) {
            if !hold.has_left_its_place(event.position) {
                return;
            }
            self.menu = None;
            let rail = cx.weak_entity();
            let escape = cx.intercept_keystrokes(move |event, _, cx| {
                if event.keystroke.key == "escape" {
                    let _ = rail.update(cx, |rail, cx| {
                        rail.let_go();
                        cx.notify();
                    });
                    cx.stop_propagation();
                }
            });
            hold.stage = Stage::Lifted(Lifted {
                by: Pixels::ZERO,
                gap: None,
                _escape: Some(escape),
            });
        }
        if let Stage::Lifted(lifted) = &mut hold.stage {
            lifted.by = event.position.y - hold.from.y;
            lifted.gap = is_in_the_window(event.position, window)
                .then(|| gap_at(event.position.y, hold.menu, &self.order, &self.slots))
                .flatten();
            cx.notify();
        }
    }

    fn let_go(&mut self) {
        self.hold = self.hold.take().and_then(|hold| match hold.stage {
            Stage::Pressed => None,
            Stage::Lifted(_) | Stage::Over => Some(Hold {
                stage: Stage::Over,
                ..hold
            }),
        });
    }

    fn drop_at(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let lifted = self.lifted().map(|(menu, lifted)| (menu, lifted.by));
        self.let_go();
        let Some((menu, by)) = lifted else { return };
        cx.notify();
        let gap = is_in_the_window(at, window)
            .then(|| gap_at(at.y, menu, &self.order, &self.slots))
            .flatten();
        if let Some(gap) = gap {
            let place = place_in(gap, self.order.place_of(menu));
            let order = self.order.moved(menu, place);
            self.arrange(order, Some((menu, by)), Said::Moved(menu, place), cx);
        }
    }

    fn was_a_drag(&self, event: &ClickEvent) -> bool {
        let is_over = |hold: &Hold| !matches!(hold.stage, Stage::Pressed);
        matches!(event, ClickEvent::Mouse(_)) && self.hold.as_ref().is_some_and(is_over)
    }

    fn on_key(
        &mut self,
        menu: RailMenu,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = event.keystroke.modifiers;
        let alone = |is_held: bool| is_held && held.number_of_modifiers() == 1;
        match event.keystroke.key.as_str() {
            "up" if alone(held.alt) => self.step(menu, -1, cx),
            "down" if alone(held.alt) => self.step(menu, 1, cx),
            "enter" if alone(held.control) => self.open_menu(menu, window, cx),
            "f10" if alone(held.shift) => self.open_menu(menu, window, cx),
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }

    fn can(&self, of: RailMenu, arrange: Arrange) -> bool {
        let place = self.order.place_of(of);
        match arrange {
            Arrange::Up => place > 0,
            Arrange::Down => place + 1 < RailMenu::ALL.len(),
            Arrange::Reset => true,
        }
    }

    fn open_menu(&mut self, of: RailMenu, window: &mut Window, cx: &mut Context<Self>) {
        if self.lifted().is_some() {
            return;
        }
        let highlighted = Arrange::ALL.iter().position(|item| self.can(of, *item));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.menu = Some(OpenMenu {
            of,
            highlighted: highlighted.unwrap_or_default(),
            focus,
        });
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<RailMenu> {
        let OpenMenu { of, focus, .. } = self.menu.take()?;
        if focus.is_focused(window) {
            self.focus_of(of).focus(window, cx);
        }
        cx.notify();
        Some(of)
    }

    fn on_menu(&mut self, event: MenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            MenuEvent::Highlight(index) => {
                if let Some(menu) = &mut self.menu {
                    menu.highlighted = index;
                    cx.notify();
                }
            }
            MenuEvent::Close => {
                self.close_menu(window, cx);
            }
            MenuEvent::Pick(index) => {
                let Some(of) = self.close_menu(window, cx) else {
                    return;
                };
                match Arrange::ALL.get(index) {
                    Some(Arrange::Up) => self.step(of, -1, cx),
                    Some(Arrange::Down) => self.step(of, 1, cx),
                    Some(Arrange::Reset) => {
                        self.arrange(MenuOrder::FIRST, None, Said::Reset, cx);
                    }
                    None => {}
                }
            }
        }
    }

    fn context_menu(&self, cx: &mut Context<Self>) -> Option<ContextMenu> {
        let menu = self.menu.as_ref()?;
        let slot = self.slots[self.order.place_of(menu.of)];
        let place = slot.top_right() + point(px(-14.), px(8.));
        let items = Arrange::ALL.map(|item| MenuItem {
            id: item.id().into(),
            title: item.title().text(cx),
            about: None,
            tone: MenuTone::Plain,
            is_disabled: !self.can(menu.of, item),
        });
        let rail = cx.entity();
        Some(
            ContextMenu::new(
                Msg::RailArrange.text(cx),
                items.into(),
                menu.highlighted,
                (Bounds::new(place, Size::default()), PopupSide::Left),
                &menu.focus,
                move |event, window, cx| {
                    rail.update(cx, |rail, cx| rail.on_menu(event, window, cx));
                },
            )
            .keys(0, with_option("⌥↑", "up"))
            .keys(1, with_option("⌥↓", "down"))
            .group_from(2),
        )
    }

    fn slid(&mut self, window: &Window, cx: &App) -> impl Fn(&Self, RailMenu) -> Pixels + use<> {
        let elapsed = |slide: &Slide| {
            let now = cx.background_executor().now();
            now.saturating_duration_since(slide.since)
        };
        let part = self.slide.as_ref().map(elapsed).unwrap_or(SLIDES_FOR);
        if part >= SLIDES_FOR {
            self.slide = None;
        } else {
            window.request_animation_frame();
        }
        let left = (1. - part.as_secs_f32() / SLIDES_FOR.as_secs_f32()).powi(3);
        move |rail, menu| {
            rail.slide.as_ref().map_or(Pixels::ZERO, |slide| {
                let top = |order: &MenuOrder| rail.slots[order.place_of(menu)].top();
                let lifted = slide.lifted.filter(|(lifted, _)| *lifted == menu);
                let by = lifted.map_or(Pixels::ZERO, |(_, by)| by);
                (top(&slide.before) + by - top(&rail.order)) * left
            })
        }
    }

    fn slot(&self, place: usize, content: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let gap = self.lifted().and_then(|(_, lifted)| lifted.gap);
        let is_last = place + 1 == RailMenu::ALL.len();
        let rail = cx.entity();
        div()
            .relative()
            .flex_none()
            .w_full()
            .on_prepaint(move |bounds, _, cx| {
                rail.update(cx, |rail, _| rail.slots[place] = bounds);
            })
            .child(content)
            .children((gap == Some(place)).then(|| landing_line(cx).top(px(-3.))))
            .children((is_last && gap == Some(place + 1)).then(|| landing_line(cx).bottom(px(-3.))))
            .into_any_element()
    }

    pub fn draw(
        &mut self,
        current: Menu,
        waiting: impl Fn(Menu) -> usize,
        on_pick: impl Fn(Menu, &mut Window, &mut App) + Clone + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let slid = self.slid(window, cx);
        let is_lifting = self.lifted().is_some();
        let item = |menu: Menu, cx: &App| {
            item(menu, menu == current, waiting(menu), cx).when(
                menu != current && !is_lifting,
                |item| {
                    let hover = tokens.hover;
                    item.hover(move |style| style.bg(hover))
                },
            )
        };
        let mut slots = Vec::with_capacity(RailMenu::ALL.len());
        for (place, menu) in self.order.into_iter().enumerate() {
            let on_pick = on_pick.clone();
            let shown =
                item(menu.into(), cx)
                    .focus(self.focus_of(menu))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |rail, event: &MouseDownEvent, _, _| {
                            rail.press(menu, event.position);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |rail, _, window, cx| {
                            window.prevent_default();
                            rail.open_menu(menu, window, cx);
                        }),
                    )
                    .on_key_down(cx.listener(move |rail, event, window, cx| {
                        rail.on_key(menu, event, window, cx)
                    }))
                    .on_click(cx.listener(move |rail, event, window, cx| {
                        if !rail.was_a_drag(event) {
                            on_pick(menu.into(), window, cx);
                        }
                    }));
            let moved = div().relative().w_full();
            let content = match self.lifted().filter(|(lifted, _)| *lifted == menu) {
                Some((_, lifted)) => deferred(
                    moved
                        .top(lifted.by)
                        .rounded(px(RADIUS))
                        .bg(tokens.lifted)
                        .shadow(vec![
                            BoxShadow::new(px(0.), px(8.), black().opacity(0.3))
                                .blur_radius(px(22.)),
                        ])
                        .opacity(0.96)
                        .child(shown),
                )
                .into_any_element(),
                None => moved.top(slid(self, menu)).child(shown).into_any_element(),
            };
            slots.push(self.slot(place, content, cx));
        }
        let settings = item(Menu::Settings, cx)
            .on_click(move |_, window, cx| on_pick(Menu::Settings, window, cx));
        self.said.take_if(|(_, told_in)| *told_in != language(cx));
        let said = self.said.map(|(said, _)| said.message(cx).text(cx));
        div()
            .id("rail")
            .test_support()
            .role(Role::TabList)
            .named(Msg::RailLabel.text(cx))
            .capture_action(cx.listener(|rail, _: &ShowMenuAt, window, cx| {
                rail.close_menu(window, cx);
            }))
            .capture_action(cx.listener(|rail, _: &OpenSettings, window, cx| {
                rail.close_menu(window, cx);
            }))
            .capture_action(cx.listener(|rail, _: &About, window, cx| {
                rail.close_menu(window, cx);
            }))
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(RAIL_WIDTH))
            .h_full()
            .px(px(6.))
            .py(px(10.))
            .gap(px(4.))
            .border_r_1()
            .border_color(tokens.line)
            .children(slots)
            .child(div().flex_1())
            .child(settings)
            .child(follow(cx.entity(), is_lifting))
            .children(said.map(|said| spoken("rail-said", said)))
            .children(self.context_menu(cx))
            .into_any_element()
    }
}

fn with_option(shown: &'static str, key: &'static str) -> MenuKeys {
    MenuKeys {
        shown,
        held: Modifiers::alt(),
        key,
    }
}

fn is_in_the_window(at: Point<Pixels>, window: &Window) -> bool {
    Bounds::new(Point::default(), window.viewport_size()).contains(&at)
}

fn landing_line(cx: &App) -> impl IntoElement + Styled {
    let accent = tokens(cx).accent;
    div()
        .id("rail-line")
        .test_support()
        .absolute()
        .left(px(4.))
        .right(px(4.))
        .h(px(2.))
        .rounded(px(2.))
        .bg(accent)
        .child(
            div()
                .absolute()
                .top(px(-3.))
                .left(px(-3.))
                .size(px(8.))
                .rounded_full()
                .bg(accent),
        )
}

fn follow(rail: Entity<Rail>, is_lifting: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            if is_lifting {
                window.set_window_cursor_style(CursorStyle::ClosedHand);
            }
            let moving = rail.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase.capture() && moving.read(cx).hold.is_some() {
                    moving.update(cx, |rail, cx| rail.drag_to(event, window, cx));
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left {
                    rail.update(cx, |rail, cx| rail.drop_at(event.position, window, cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

fn item(menu: Menu, is_current: bool, waiting: usize, cx: &App) -> Press {
    let tokens = tokens(cx);
    let name = menu.name().text(cx);
    let label = if waiting == 0 {
        name.clone()
    } else {
        Msg::RailWaiting {
            menu: name.to_string(),
            count: digits(waiting as u64),
        }
        .text(cx)
    };
    let (from, to) = tokens.current;
    let (ink, icon_ink) = if is_current {
        (tokens.current_ink, tokens.current_icon)
    } else {
        (tokens.ink, tokens.ink)
    };
    Press::new(("menu", menu as usize), label)
        .role(Role::Tab)
        .aria_selected(is_current)
        .radius(RADIUS)
        .ring_inside()
        .flex_col()
        .w_full()
        .py(px(8.))
        .gap(px(3.))
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(ink)
        .when(is_current, |item| {
            item.font_weight(FontWeight::SEMIBOLD).bg(linear_gradient(
                100.,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            ))
        })
        .child(
            div()
                .relative()
                .child(menu.icon().sized(20.).text_color(icon_ink))
                .children(
                    menu_badge(waiting, cx)
                        .map(|badge| badge.absolute().top(px(-6.)).left(px(17.))),
                ),
        )
        .child(words(name).whitespace_nowrap())
}
