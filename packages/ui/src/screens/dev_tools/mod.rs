mod console;
mod found;
mod network;
mod performance;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod states;

use std::sync::Arc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, CursorStyle, Entity, EventEmitter, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Orientation, Pixels, Role, Subscription, Window,
    canvas, div, px,
};
use pirap_application::app_usage::AppUsage;
use pirap_application::ports::ScriptMoment;
use pirap_application::session::{ConsoleFilter, NetworkFilter, Wake, WorkspaceSession};
use pirap_components::{Button, Field, Named as _, Press, Switch, SwitchChoice, TabChoice, TabRow};
use pirap_domain::{DevToolsHeight, DevToolsTab, DocPath, Settings};
use pirap_icons::Icon;
use pirap_text::{Language, Msg, language, without_word_ends};
use pirap_themes::tokens;

use crate::shared::{Command, Outbox};
use crate::shell::{FOOTER_HEIGHT, TOP_BAR_HEIGHT};

pub use console::ConsoleEntry;
pub use network::{NetworkEntry, Outcome};

use console::Console;
use network::Network;
use performance::Performance;

const KEY_STEP: i32 = 20;
const HANDLE_HEIGHT: f32 = 10.;
const LEFT_ABOVE: f32 = 160.;
const FILTER_STEP: f32 = 66.;
const SEARCH_WIDTH: f32 = 220.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    Request {
        path: DocPath,
        at: Option<(ScriptMoment, u32)>,
    },
    Gone,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    from_y: Pixels,
    from_height: DevToolsHeight,
}

pub struct DevTools {
    outbox: Outbox,
    session: Option<Arc<WorkspaceSession>>,
    read: Option<(DevToolsTab, u64)>,
    is_open: bool,
    height: DevToolsHeight,
    tab: DevToolsTab,
    drag: Option<Drag>,
    handle: FocusHandle,
    console: Console,
    network: Network,
    performance: Performance,
    is_in_workspace: bool,
    spoken: Option<&'static Language>,
    _following: Option<gpui_kit::Task<()>>,
    _typed: [Subscription; 2],
}

impl EventEmitter<Opened> for DevTools {}

fn moved(height: DevToolsHeight, by: i32) -> DevToolsHeight {
    let pixels = i32::from(height.pixels()) + by;
    DevToolsHeight::clamped(u16::try_from(pixels.max(0)).unwrap_or(u16::MAX))
}

fn search_field(
    window: &mut Window,
    cx: &mut Context<DevTools>,
) -> (Entity<InputState>, Subscription) {
    let field = cx.new(|cx| InputState::new(window, cx));
    let typed = cx.subscribe(&field, |tools: &mut DevTools, _, event, cx| {
        if matches!(event, InputEvent::Change) {
            tools.read_again(cx);
        }
    });
    (field, typed)
}

impl DevTools {
    pub fn new(
        outbox: Outbox,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (console_search, console_typed) = search_field(window, cx);
        let (network_search, network_typed) = search_field(window, cx);
        Self {
            outbox,
            session: None,
            read: None,
            is_open: false,
            height: settings.dev_tools_height,
            tab: settings.dev_tools_tab,
            drag: None,
            handle: cx.focus_handle().tab_stop(true),
            console: Console::new(console_search, cx),
            network: Network::new(network_search, cx),
            performance: Performance::default(),
            is_in_workspace: false,
            spoken: None,
            _following: None,
            _typed: [console_typed, network_typed],
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.is_open = !self.is_open;
        self.drag = None;
        self.follow_the_tab(cx);
        cx.notify();
    }

    pub fn show_tab(&mut self, tab: DevToolsTab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.follow_the_tab(cx);
        cx.notify();
    }

    pub fn measure_with(&mut self, usage: AppUsage) {
        self.performance.usage = Some(usage);
    }

    pub fn come_back(&mut self, cx: &mut Context<Self>) {
        self.is_in_workspace = true;
        self.follow_the_tab(cx);
    }

    fn follow_the_tab(&mut self, cx: &mut Context<Self>) {
        let is_shown = self.is_open && self.is_in_workspace && self.tab == DevToolsTab::Performance;
        self.performance.follow(is_shown, cx);
    }

    pub fn attach(&mut self, session: Arc<WorkspaceSession>, cx: &mut Context<Self>) {
        let (sender, mut woken) = futures_channel::mpsc::unbounded();
        let wake: Wake = Arc::new(move || {
            let _ = sender.unbounded_send(());
        });
        session.follow_dev_log(wake);
        self._following = Some(cx.spawn(async move |tools, cx| {
            while woken.recv().await.is_ok() {
                if tools.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        }));
        self.session = Some(session);
        self.come_back(cx);
        self.forget(cx);
    }

    pub fn step_back(&mut self, cx: &mut Context<Self>) {
        self.is_in_workspace = false;
        self.follow_the_tab(cx);
    }

    fn open_where_it_is_now(
        &self,
        logged: &DocPath,
        moves_seen: usize,
        at: Option<(ScriptMoment, u32)>,
        cx: &mut Context<Self>,
    ) {
        let path = match &self.session {
            Some(session) => session.place_now(logged, moves_seen),
            None => Some(logged.clone()),
        };
        cx.emit(path.map_or(Opened::Gone, |path| Opened::Request { path, at }));
    }

    fn forget(&mut self, cx: &mut Context<Self>) {
        self.console.forget();
        self.network.forget();
        self.read_again(cx);
    }

    fn read_again(&mut self, cx: &mut Context<Self>) {
        self.read = None;
        cx.notify();
    }

    fn read_the_log(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let now = (self.tab, session.dev_log_revision());
        if self.read == Some(now) {
            return;
        }
        let is_looked_for = match self.tab {
            DevToolsTab::Console => self.look_for::<ConsoleFilter>(&session, cx),
            DevToolsTab::Network => self.look_for::<NetworkFilter>(&session, cx),
            DevToolsTab::Performance => false,
        };
        if is_looked_for {
            self.read = Some(now);
        }
    }

    fn word_the_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let spoken = language(cx);
        if self.spoken == Some(spoken) {
            return;
        }
        self.spoken = Some(spoken);
        let placeholder = without_word_ends(&Msg::DevToolsSearch.text(cx));
        for field in [&self.console.found.search, &self.network.found.search] {
            field.update(cx, |field, cx| {
                field.set_placeholder(placeholder.clone(), window, cx);
            });
        }
    }

    fn choose_height(&mut self, height: DevToolsHeight, cx: &mut Context<Self>) {
        if self.height != height {
            self.height = height;
            self.outbox.send(Command::ResizeDevTools(height), cx);
            cx.notify();
        }
    }

    fn on_handle_key(
        &mut self,
        event: &KeyDownEvent,
        shown: DevToolsHeight,
        cx: &mut Context<Self>,
    ) {
        let height = match event.keystroke.key.as_str() {
            "up" => moved(shown, KEY_STEP),
            "down" => moved(shown, -KEY_STEP),
            "home" => DevToolsHeight::MIN,
            "end" => DevToolsHeight::MAX,
            _ => return,
        };
        self.choose_height(height, cx);
        cx.stop_propagation();
    }

    fn drag_to(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        let by = f32::from(drag.from_y - y).round();
        let height = moved(drag.from_height, by as i32);
        if self.height != height {
            self.height = height;
            cx.notify();
        }
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if self.height != drag.from_height {
            self.outbox.send(Command::ResizeDevTools(self.height), cx);
        }
        cx.notify();
    }

    fn resize_handle(
        &self,
        shown: DevToolsHeight,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = tokens(cx);
        let is_marked = self.drag.is_some()
            || self.handle.is_focused(window) && window.last_input_was_keyboard();
        let tools = cx.entity();
        let is_dragging = self.drag.is_some();
        let follow = canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                if !is_dragging {
                    return;
                }
                let moving = tools.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    moving.update(cx, |tools, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            tools.drag_to(event.position.y, cx);
                        } else {
                            tools.release(cx);
                        }
                    });
                });
                window.on_mouse_event(move |event: &MouseUpEvent, _, _, cx| {
                    tools.update(cx, |tools, cx| {
                        tools.drag_to(event.position.y, cx);
                        tools.release(cx);
                    });
                });
            },
        );
        div()
            .id("dev-height")
            .test_support()
            .role(Role::Splitter)
            .named(Msg::DevToolsHeight.text(cx))
            .aria_orientation(Orientation::Horizontal)
            .aria_numeric_value(shown.pixels().into())
            .aria_min_numeric_value(DevToolsHeight::MIN.pixels().into())
            .aria_max_numeric_value(DevToolsHeight::MAX.pixels().into())
            .track_focus(&self.handle)
            .group("dev-height")
            .absolute()
            .left_0()
            .right_0()
            .top(px(-HANDLE_HEIGHT / 2.))
            .h(px(HANDLE_HEIGHT))
            .cursor(CursorStyle::ResizeUpDown)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |tools, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    tools.handle.focus(window, cx);
                    if event.click_count == 2 {
                        tools.drag = None;
                        tools.choose_height(DevToolsHeight::default(), cx);
                        return;
                    }
                    tools.drag = Some(Drag {
                        from_y: event.position.y,
                        from_height: shown,
                    });
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(move |tools, event, _, cx| {
                tools.on_handle_key(event, shown, cx);
            }))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(4.))
                    .h(px(2.))
                    .group_hover("dev-height", |style| style.bg(tokens.accent))
                    .when(is_marked, |line| line.bg(tokens.accent)),
            )
            .child(follow.size_0())
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = cx.entity();
        let outbox = self.outbox.clone();
        let choices = vec![
            TabChoice::new(DevToolsTab::Console, Msg::DevToolsConsole.text(cx)),
            TabChoice::new(DevToolsTab::Network, Msg::DevToolsNetwork.text(cx)),
            TabChoice::new(DevToolsTab::Performance, Msg::DevToolsPerformance.text(cx)),
        ];
        let tabs = TabRow::new(
            "dev-tabs",
            Msg::DevToolsOpen.text(cx),
            choices,
            self.tab,
            move |tab, _, cx| {
                tools.update(cx, |tools, cx| tools.show_tab(*tab, cx));
                outbox.send(Command::ShowDevToolsTab(*tab), cx);
            },
        );
        let close = Msg::DevToolsClose.text(cx);
        div().relative().flex_none().child(tabs).child(
            div().absolute().top(px(5.)).right(px(8.)).child(
                Press::new("dev-close", close)
                    .radius(6.)
                    .size(px(28.))
                    .on_click(cx.listener(|tools, _, _, cx| tools.toggle(cx)))
                    .child(Icon::Close.sized(15.).text_color(tokens(cx).muted)),
            ),
        )
    }
}

fn filter_switch<T: Clone + PartialEq + 'static>(
    id: &'static str,
    choices: Vec<(T, Msg)>,
    current: T,
    on_pick: impl Fn(&T, &mut Window, &mut gpui_kit::App) + 'static,
    cx: &gpui_kit::App,
) -> AnyElement {
    let width = choices.iter().map(|_| FILTER_STEP).sum::<f32>();
    let choices = choices
        .into_iter()
        .map(|(value, name)| SwitchChoice {
            value,
            name: name.text(cx),
        })
        .collect();
    div()
        .flex()
        .flex_none()
        .w(px(width))
        .child(Switch::new(
            id,
            Msg::DevToolsFilter.text(cx),
            choices,
            current,
            on_pick,
        ))
        .into_any_element()
}

fn toolbar(
    filter: AnyElement,
    search: (&'static str, &Entity<InputState>),
    clear: Button,
    cx: &gpui_kit::App,
) -> AnyElement {
    let (id, state) = search;
    div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(6.))
        .child(filter)
        .child(Field::new(id, Msg::DevToolsSearch.text(cx), state).w(px(SEARCH_WIDTH)))
        .child(div().flex_1())
        .child(clear)
        .into_any_element()
}

fn no_entries(title: Msg, about: Msg, cx: &gpui_kit::App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(pirap_components::Notice::new(title.text(cx), about))
        .into_any_element()
}

impl Render for DevTools {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.word_the_fields(window, cx);
        self.read_the_log(cx);
        let tokens = tokens(cx);
        let room =
            f32::from(window.viewport_size().height) - TOP_BAR_HEIGHT - FOOTER_HEIGHT - LEFT_ABOVE;
        let room = DevToolsHeight::clamped(room.max(0.) as u16);
        let shown = if self.height.pixels() > room.pixels() {
            room
        } else {
            self.height
        };
        let body = match self.tab {
            DevToolsTab::Console => self.console_view(window, cx).into_any_element(),
            DevToolsTab::Network => self.network_view(window, cx).into_any_element(),
            DevToolsTab::Performance => self.performance.view(cx),
        };
        div()
            .id("dev-tools")
            .test_support()
            .role(Role::Group)
            .named(Msg::DevToolsOpen.text(cx))
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .h(px(f32::from(shown.pixels())))
            .bg(tokens.panel)
            .border_t_1()
            .border_color(tokens.line)
            .child(self.header(cx))
            .child(body)
            .child(self.resize_handle(shown, window, cx))
    }
}
