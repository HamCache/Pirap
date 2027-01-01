use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Entity, IntoElement, MouseButton, Window, WindowControlArea, div, px};
use pirap_components::{Choice, Dropdown, PopupSide, Press, Sidebar, words};
use pirap_domain::{DocPath, WorkspaceRoot};
use pirap_icons::Icon;
use pirap_text::{LANGUAGES, Msg, digits, language};
use pirap_themes::{look, tokens};

use crate::screens::choose::model::Recent;
use crate::screens::environment::model::EnvironmentItem;
use crate::shared::{Command, Outbox, home_path};
use crate::shell::SearchBox;

pub const TOP_BAR_HEIGHT: f32 = 52.;
const ROOM_FOR_TRAFFIC_LIGHTS: f32 = 90.;

pub fn language_dropdown(outbox: &Outbox, cx: &App) -> impl IntoElement {
    let choices = LANGUAGES
        .iter()
        .map(|language| {
            Choice::new(language.to_code(), language.name, language.described)
                .shown_closed_as(language.short)
        })
        .collect();
    let outbox = outbox.clone();
    Dropdown::new(
        "language",
        Msg::TopLanguage.text(cx),
        choices,
        Some(&language(cx).to_code()),
        move |code, _, cx| outbox.send(Command::SwitchLanguage(code.clone()), cx),
    )
    .pill(Icon::Globe)
    .side(PopupSide::Right)
}

pub fn theme_button(outbox: &Outbox, cx: &App) -> impl IntoElement {
    let (icon, label) = match look(cx).scheme {
        pirap_themes::Scheme::Light => (Icon::Moon, Msg::TopToDark),
        pirap_themes::Scheme::Dark => (Icon::Sun, Msg::TopToLight),
    };
    let tokens = tokens(cx);
    let outbox = outbox.clone();
    let other = look(cx).scheme.other();
    Press::new("theme", label.text(cx))
        .radius(9.)
        .flex_none()
        .w(px(34.))
        .h(px(30.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.pill)
        .hover(|style| style.border_color(tokens.accent))
        .on_click(move |_, _, cx| outbox.send(Command::SwitchTheme(other), cx))
        .child(icon.sized(16.).text_color(tokens.ink))
}

fn sidebar_button(sidebar: Entity<Sidebar>, cx: &App) -> impl IntoElement {
    let is_hidden = sidebar.read(cx).is_hidden();
    let label = if is_hidden {
        Msg::SidebarShow
    } else {
        Msg::SidebarHide
    };
    let tokens = tokens(cx);
    Press::new("toggle-sidebar", label.text(cx))
        .radius(9.)
        .flex_none()
        .w(px(34.))
        .h(px(30.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.pill)
        .aria_expanded(!is_hidden)
        .hover(|style| style.border_color(tokens.accent))
        .on_click(move |_, _, cx| sidebar.update(cx, Sidebar::toggle))
        .child(Icon::Sidebar.sized(16.).text_color(tokens.ink))
}

pub fn brand_controls(outbox: &Outbox, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .child(language_dropdown(outbox, cx))
        .child(theme_button(outbox, cx))
}

#[derive(Debug, Clone, PartialEq)]
enum Destination {
    Workspace(WorkspaceRoot),
    Another,
}

type OnOpenAnother = Box<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct TopBar {
    outbox: Outbox,
    root: WorkspaceRoot,
    recent: Vec<Recent>,
    environments: Vec<EnvironmentItem>,
    active: Option<DocPath>,
    sidebar: Option<Entity<Sidebar>>,
    search: Option<Entity<SearchBox>>,
    on_open_another: OnOpenAnother,
}

impl TopBar {
    pub fn new(
        outbox: Outbox,
        root: WorkspaceRoot,
        on_open_another: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            outbox,
            root,
            recent: Vec::new(),
            environments: Vec::new(),
            active: None,
            sidebar: None,
            search: None,
            on_open_another: Box::new(on_open_another),
        }
    }

    pub fn sidebar(mut self, sidebar: Entity<Sidebar>) -> Self {
        self.sidebar = Some(sidebar);
        self
    }

    pub fn search(mut self, search: Entity<SearchBox>) -> Self {
        self.search = Some(search);
        self
    }

    pub fn recent(mut self, recent: Vec<Recent>) -> Self {
        self.recent = recent;
        self
    }

    pub fn environments(mut self, items: Vec<EnvironmentItem>, active: Option<DocPath>) -> Self {
        self.environments = items;
        self.active = active;
        self
    }
}

impl TopBar {
    fn workspaces(&self, cx: &App) -> Vec<Choice<Destination>> {
        let choice = |root: &WorkspaceRoot| {
            Choice::new(
                Destination::Workspace(root.clone()),
                root.folder_name(),
                home_path(root.as_path()),
            )
        };
        let mut choices = vec![choice(&self.root)];
        choices.extend(
            self.recent
                .iter()
                .map(|recent| &recent.root)
                .filter(|root| **root != self.root)
                .map(choice),
        );
        choices.push(Choice::new(
            Destination::Another,
            Msg::TopOpenOther.text(cx),
            Msg::TopOpenOtherAbout.text(cx),
        ));
        choices
    }

    fn environment_choices(&self, cx: &App) -> Vec<Choice<Option<DocPath>>> {
        self.environments
            .iter()
            .map(|item| {
                Choice::new(
                    Some(item.path.clone()),
                    item.title.clone(),
                    Msg::CommonVariables {
                        count: digits(item.variables as u64),
                    }
                    .text(cx),
                )
            })
            .chain([Choice::new(
                None,
                Msg::TopNoEnvironment.text(cx),
                Msg::TopNoEnvironmentAbout.text(cx),
            )])
            .collect()
    }

    fn search_box(search: Entity<SearchBox>, cx: &App) -> impl IntoElement {
        let tokens = tokens(cx);
        let placed = search.clone();
        let opened = search.clone();
        let button = Press::new("search", Msg::TopSearch.text(cx))
            .radius(9.)
            .w_full()
            .h(px(30.))
            .px(px(11.))
            .gap(px(7.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.pill)
            .hover(|style| style.border_color(tokens.accent))
            .on_click(move |_, window, cx| {
                opened.update(cx, |search, cx| search.open(window, cx));
            })
            .child(Icon::Search.sized(16.).text_color(tokens.ink))
            .child(words(Msg::TopSearch.text(cx)))
            .child(div().flex_1())
            .child(words("⌘K").text_color(tokens.muted));
        div()
            .flex_shrink(1.)
            .w(px(240.))
            .min_w(px(118.))
            .child(button)
            .child(search)
            .on_prepaint(move |bounds, _, cx| {
                placed.update(cx, |search, _| search.place_under(bounds));
            })
    }
}

impl RenderOnce for TopBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let workspaces = self.workspaces(cx);
        let environments = self.environment_choices(cx);
        let here = Destination::Workspace(self.root.clone());
        let (to_workspace, to_environment) = (self.outbox.clone(), self.outbox.clone());
        let on_open_another = self.on_open_another;
        let is_full_screen = window.is_fullscreen();
        let grip = |grip: Div| {
            grip.window_control_area(WindowControlArea::Drag)
                .on_mouse_down(MouseButton::Left, |event, window, _| {
                    if event.click_count == 2 {
                        window.titlebar_double_click();
                    } else {
                        window.start_window_move();
                    }
                })
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(TOP_BAR_HEIGHT))
            .gap(px(10.))
            .pr(px(14.))
            .border_b_1()
            .border_color(tokens.line)
            .child(grip(div()).h_full().flex_none().w(px(if is_full_screen {
                4.
            } else {
                ROOM_FOR_TRAFFIC_LIGHTS - 10.
            })))
            .children(self.sidebar.map(|sidebar| sidebar_button(sidebar, cx)))
            .child(
                Dropdown::new(
                    "workspace",
                    Msg::TopWorkspace.text(cx),
                    workspaces,
                    Some(&here),
                    move |destination, window, cx| match destination {
                        Destination::Workspace(root) => {
                            to_workspace.send(Command::OpenWorkspace(root.clone()), cx);
                        }
                        Destination::Another => on_open_another(window, cx),
                    },
                )
                .pill(Icon::Folder),
            )
            .child(grip(div()).h_full().flex_1())
            .children(self.search.map(|search| Self::search_box(search, cx)))
            .child(
                Dropdown::new(
                    "environment",
                    Msg::TopEnvironment.text(cx),
                    environments,
                    Some(&self.active),
                    move |environment, _, cx| {
                        to_environment.send(Command::UseEnvironment(environment.clone()), cx);
                    },
                )
                .pill(Icon::Sliders)
                .side(PopupSide::Right),
            )
            .child(language_dropdown(&self.outbox, cx))
            .child(theme_button(&self.outbox, cx))
    }
}
