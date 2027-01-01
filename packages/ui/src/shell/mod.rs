mod footer;
pub(crate) mod rail;
mod search;
mod top_bar;
mod typing;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FocusHandle, SharedString, Subscription, Window, div, px, relative,
};
use pirap_application::session::{Found, FoundKind};
use pirap_components::{ModalFocus, Sidebar, SidebarEvent, Toast, Toasts};
use pirap_domain::{Settings, WorkspaceRoot};
use pirap_text::Msg;
use pirap_themes::{LINE_HEIGHT, Look, Scheme, TEXT_SIZE, look, painted, rim, text_font, tokens};

use crate::actions::{
    About, CloseTab, CloseWindow, Minimize, NewRequest, NextTab, OpenFolder, OpenSearch,
    OpenSettings, PreviousTab, Quit, SaveDocument, SendRequest, ShowMenuAt, StopRequest,
    ToggleDevTools, ToggleSidebar, Zoom,
};
use crate::screens::choose::model::Chooser;
use crate::screens::dev_tools::Opened;
use crate::screens::leaving::model::Leaving;
use crate::screens::request::model::StoppedBy;
use crate::screens::settings::model::SettingsPage;
use crate::screens::{
    BranchPanel, ChooseScreen, CookiePanel, DevTools, EnvironmentScreen, GitScreen, GitTab,
    HistoryScreen, RequestScreen, SettingsScreen, leave_modal, soon, soon_sidebar,
};
use crate::shared::{Command, Menu, Outbox, WorkspaceModel};

pub use footer::{FOOTER_HEIGHT, Footer, footer_button};
pub use rail::{RAIL_WIDTH, Rail};
pub use search::{Picked, SearchBox};
pub use top_bar::{TOP_BAR_HEIGHT, TopBar, brand_controls, language_dropdown, theme_button};

use typing::Typing;

const TEXT_FIELD: &str = "Input";
const WINDOW_RADIUS: f32 = 16.;

pub struct Shell {
    pub outbox: Outbox,
    pub workspace: WorkspaceModel,
    pub chooser: Entity<ChooseScreen>,
    pub request: Entity<RequestScreen>,
    pub environment: Entity<EnvironmentScreen>,
    pub history: Entity<HistoryScreen>,
    pub git: Entity<GitScreen>,
    pub settings: Entity<SettingsScreen>,
    pub branches: Entity<BranchPanel>,
    pub cookies: Entity<CookiePanel>,
    pub sidebar: Entity<Sidebar>,
    pub rail: Entity<Rail>,
    pub toasts: Entity<Toasts>,
    pub search: Entity<SearchBox>,
    pub dev_tools: Entity<DevTools>,
    version: SharedString,
    is_choosing: bool,
    menu: Menu,
    root: FocusHandle,
    leaving: Option<(Leaving, ModalFocus)>,
    typing: Typing,
    _sidebar_moves: Subscription,
    _search_picks: Subscription,
    _dev_tools_opens: Subscription,
    _focus_lost: Subscription,
}

impl Shell {
    pub fn new(
        outbox: Outbox,
        version: SharedString,
        settings: &Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let typing = Typing::watch(cx);
        let sidebar =
            cx.new(|cx| Sidebar::new(settings.sidebar_width, settings.sidebar_is_hidden, cx));
        let moves = cx.subscribe(&sidebar, |shell, _, event, cx| match event {
            SidebarEvent::Resized(width) => {
                shell.outbox.send(Command::ResizeSidebar(*width), cx);
            }
            SidebarEvent::Hidden(is_hidden) => {
                shell.outbox.send(Command::HideSidebar(*is_hidden), cx);
                cx.notify();
            }
        });
        let search = cx.new(|cx| SearchBox::new(outbox.clone(), window, cx));
        let picks = cx.subscribe(&search, |shell, _, Picked(found), cx| {
            shell.open_found(found, cx);
        });
        let dev_tools = cx.new(|cx| DevTools::new(outbox.clone(), settings, window, cx));
        let opens = cx.subscribe_in(&dev_tools, window, |shell, _, opened, window, cx| {
            shell.open_from_dev_tools(opened, window, cx);
        });
        let root = cx.focus_handle();
        root.focus(window, cx);
        let focus_lost = cx.on_focus_lost(window, |shell, window, cx| {
            shell.catch_the_focus(window, cx);
        });
        Self {
            chooser: cx.new(|_| ChooseScreen::new(outbox.clone())),
            request: cx.new(|cx| RequestScreen::new(outbox.clone(), cx)),
            environment: cx.new(|cx| EnvironmentScreen::new(outbox.clone(), cx)),
            history: cx.new(|cx| HistoryScreen::new(outbox.clone(), cx)),
            git: cx.new(|cx| GitScreen::new(outbox.clone(), settings.changed_files, window, cx)),
            settings: cx.new(|cx| SettingsScreen::new(outbox.clone(), window, cx)),
            branches: cx.new(|cx| BranchPanel::new(outbox.clone(), window, cx)),
            cookies: cx.new(|cx| CookiePanel::new(outbox.clone(), window, cx)),
            toasts: cx.new(|_| Toasts::default()),
            sidebar,
            search,
            dev_tools,
            rail: cx.new(|cx| Rail::new(outbox.clone(), settings.menu_order.menus(), cx)),
            outbox,
            version,
            workspace: WorkspaceModel::default(),
            is_choosing: true,
            menu: Menu::Request,
            root,
            leaving: None,
            typing,
            _sidebar_moves: moves,
            _search_picks: picks,
            _dev_tools_opens: opens,
            _focus_lost: focus_lost,
        }
    }

    fn catch_the_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.leaving.is_none() && self.branches.read(cx).is_open() {
            self.branches
                .update(cx, |branches, cx| branches.focus_the_search(window, cx));
        } else if self.leaving.is_none() && self.cookies.read(cx).is_open() {
            self.cookies
                .update(cx, |cookies, cx| cookies.focus_the_window(window, cx));
        } else if self.leaving.is_none() && self.history.read(cx).has_modal() {
            self.history
                .update(cx, |history, cx| history.focus_the_window(window, cx));
        } else {
            self.root.focus(window, cx);
        }
    }

    pub fn menu(&self) -> Menu {
        self.menu
    }

    pub fn is_choosing(&self) -> bool {
        self.is_choosing || self.workspace.root.is_none()
    }

    pub fn is_at(&self, menu: Menu) -> bool {
        self.menu == menu && !self.is_choosing()
    }

    pub(crate) fn typed_so_far(&self) -> u64 {
        self.typing.so_far()
    }

    pub fn is_busy(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        let is_typing = || {
            let contexts = window.context_stack();
            contexts.iter().any(|context| context.contains(TEXT_FIELD))
        };
        self.is_choosing() || self.has_modal(cx) || is_typing()
    }

    pub fn has_modal(&self, cx: &gpui_kit::App) -> bool {
        self.request.read(cx).has_modal() || self.has_modal_besides_the_requests(cx)
    }

    pub(crate) fn has_modal_besides_the_requests(&self, cx: &gpui_kit::App) -> bool {
        self.leaving.is_some()
            || self.environment.read(cx).has_modal()
            || self.settings.read(cx).has_modal()
            || self.branches.read(cx).is_open()
            || self.cookies.read(cx).is_open()
            || self.history.read(cx).has_modal()
    }

    pub fn ask_to_leave(
        &mut self,
        leaving: Option<Leaving>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, focus)) = self.leaving.take() {
            focus.close(window, cx);
        }
        self.leaving = leaving.map(|leaving| (leaving, ModalFocus::open(window, cx)));
        cx.notify();
    }

    pub fn enter(&mut self, root: WorkspaceRoot, cx: &mut Context<Self>) {
        self.environment
            .update(cx, |screen, cx| screen.enter(root.clone(), cx));
        self.request
            .update(cx, |screen, cx| screen.enter(root.clone(), cx));
        self.search.update(cx, SearchBox::close);
        self.branches.update(cx, BranchPanel::leave);
        self.cookies.update(cx, CookiePanel::leave);
        self.history.update(cx, HistoryScreen::leave);
        self.workspace.root = Some(root);
        self.is_choosing = false;
        cx.notify();
    }

    pub fn choose(&mut self, model: Chooser, cx: &mut Context<Self>) {
        self.is_choosing = true;
        self.search.update(cx, SearchBox::close);
        self.rail.update(cx, Rail::be_still);
        self.environment.update(cx, EnvironmentScreen::leave);
        self.request.update(cx, RequestScreen::leave);
        self.branches.update(cx, BranchPanel::leave);
        self.cookies.update(cx, CookiePanel::leave);
        self.history.update(cx, HistoryScreen::leave);
        self.dev_tools.update(cx, DevTools::step_back);
        self.chooser
            .update(cx, |chooser, cx| chooser.set(model, cx));
        cx.notify();
    }

    pub fn leave_choosing(&mut self, model: Chooser, cx: &mut Context<Self>) {
        self.is_choosing = false;
        if self.workspace.root.is_some() {
            self.dev_tools.update(cx, DevTools::come_back);
        }
        self.chooser
            .update(cx, |chooser, cx| chooser.set(model, cx));
        cx.notify();
    }

    pub fn show(&mut self, menu: Menu, cx: &mut Context<Self>) {
        if self.has_modal(cx) || self.is_choosing() || self.menu == menu {
            return;
        }
        if self.menu == Menu::Environment {
            self.environment.update(cx, EnvironmentScreen::leave);
        }
        if self.menu == Menu::Request {
            self.request.update(cx, RequestScreen::leave);
        }
        self.search.update(cx, SearchBox::close);
        self.menu = menu;
        if menu == Menu::Settings {
            self.settings.update(cx, |settings, cx| {
                let page = settings.page();
                settings.show(page, cx);
            });
        }
        self.outbox.send(Command::OpenedMenu(menu), cx);
        cx.notify();
    }

    fn open_found(&mut self, found: &Found, cx: &mut Context<Self>) {
        let (menu, command) = match found.kind {
            FoundKind::Request { .. } => {
                (Menu::Request, Command::RevealRequest(found.path.clone()))
            }
            FoundKind::Environment => (
                Menu::Environment,
                Command::ShowEnvironment(found.path.clone()),
            ),
        };
        self.show(menu, cx);
        if self.is_at(menu) {
            self.outbox.send(command, cx);
        }
    }

    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_modal(cx) && !self.is_choosing() {
            self.search
                .update(cx, |search, cx| search.toggle(window, cx));
        }
    }

    fn show_menu_at(&mut self, place: usize, cx: &mut Context<Self>) {
        if let Some(menu) = self.rail.read(cx).order().at(place) {
            self.show(menu.into(), cx);
        }
    }

    pub fn show_changes(&mut self, cx: &mut Context<Self>) {
        self.show(Menu::Git, cx);
        self.git
            .update(cx, |git, cx| git.show_tab(GitTab::Changes, cx));
    }

    fn show_settings(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        if self.has_modal(cx) {
            return;
        }
        self.show(Menu::Settings, cx);
        if self.menu == Menu::Settings {
            self.settings
                .update(cx, |settings, cx| settings.show(page, cx));
        }
    }

    fn open_folder(&mut self, cx: &mut Context<Self>) {
        if !self.has_modal(cx) {
            self.chooser
                .update(cx, |chooser, cx| chooser.ask_for_folder(cx));
        }
    }

    fn toggle_dev_tools(&mut self, cx: &mut Context<Self>) {
        if !self.has_modal(cx) && !self.is_choosing() {
            self.dev_tools.update(cx, DevTools::toggle);
            cx.notify();
        }
    }

    fn open_from_dev_tools(
        &mut self,
        opened: &Opened,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Opened::Request { path, at } = opened else {
            self.toasts.update(cx, |toasts, cx| {
                toasts.show(Toast::Problem(Msg::ToastRequestGone), cx);
            });
            return;
        };
        self.show(Menu::Request, cx);
        if !self.is_at(Menu::Request) {
            return;
        }
        self.outbox.send(Command::RevealRequest(path.clone()), cx);
        if let Some((moment, line)) = *at {
            let request = self.request.clone();
            cx.defer_in(window, move |_, window, cx| {
                request.update(cx, |screen, cx| {
                    screen.show_script_line(moment, line, window, cx);
                });
            });
        }
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if !self.has_modal(cx) && !self.is_choosing() {
            self.sidebar.update(cx, Sidebar::toggle);
        }
    }

    fn in_the_requests(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut RequestScreen, &mut Context<RequestScreen>),
    ) {
        if self.has_modal(cx) || self.is_choosing() {
            return;
        }
        self.show(Menu::Request, cx);
        self.request.update(cx, act);
    }

    fn save_what_is_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_modal(cx) || self.is_choosing() {
            return;
        }
        match self.menu {
            Menu::Request => self
                .request
                .update(cx, |requests, cx| requests.save_now(cx)),
            Menu::Environment => self
                .environment
                .update(cx, |environment, cx| environment.save_now(window, cx)),
            _ => {}
        }
    }

    fn close_tab(&mut self, cx: &mut Context<Self>) {
        if !self.is_at(Menu::Request) || !self.request.read(cx).has_tabs() {
            self.outbox.send(Command::LeaveApp, cx);
        } else if !self.has_modal(cx) {
            self.request
                .update(cx, |requests, cx| requests.close_the_active(cx));
        }
    }

    fn room_of_the_sidebar(&self, cx: &Context<Self>) -> Option<f32> {
        let sidebar = self.sidebar.read(cx);
        let has_a_field_open = match self.menu {
            Menu::Environment => self.environment.read(cx).is_naming(),
            Menu::Request => self.request.read(cx).is_naming(),
            _ => false,
        };
        let is_shown = !sidebar.is_hidden() || has_a_field_open;
        is_shown.then(|| f32::from(sidebar.width().pixels()))
    }

    fn top_bar(&self, root: WorkspaceRoot, cx: &mut Context<Self>) -> TopBar {
        let environment = self.environment.read(cx);
        let (items, active) = (
            environment.model.items.clone(),
            environment.model.active.clone(),
        );
        let recent = self.chooser.read(cx).model.recent.clone();
        let shell = cx.entity();
        TopBar::new(self.outbox.clone(), root, move |_, cx| {
            shell.update(cx, |shell, cx| shell.open_folder(cx));
        })
        .sidebar(self.sidebar.clone())
        .recent(recent)
        .environments(items, active)
        .search(self.search.clone())
    }

    fn side(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match self.menu {
            Menu::Request => self
                .request
                .update(cx, |screen, cx| screen.sidebar(window, cx)),
            Menu::Environment => {
                (self.environment).update(cx, |screen, cx| screen.sidebar(window, cx))
            }
            Menu::History => self.history.update(cx, |screen, cx| screen.sidebar(cx)),
            Menu::Git => self.git.update(cx, |screen, cx| screen.sidebar(window, cx)),
            Menu::Settings => self.settings.update(cx, |screen, cx| screen.sidebar(cx)),
            Menu::Flows | Menu::Nfts | Menu::LoadTest | Menu::Mcp => soon_sidebar(cx),
        }
    }

    fn main(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let shell = cx.entity();
        match self.menu {
            Menu::Request => self
                .request
                .update(cx, |screen, cx| screen.main(window, cx)),
            Menu::Environment => {
                (self.environment).update(cx, |screen, cx| screen.main(window, cx))
            }
            Menu::History => {
                let width = self.room_of_the_sidebar(cx).unwrap_or_default();
                let room = f32::from(window.viewport_size().width) - RAIL_WIDTH - width;
                let on_shrink = move |page, _: &mut Window, cx: &mut gpui_kit::App| {
                    shell.update(cx, |shell, cx| shell.show_settings(page, cx));
                };
                self.history
                    .update(cx, |screen, cx| screen.main(room, on_shrink, window, cx))
            }
            Menu::Git => self.git.update(cx, |screen, cx| screen.main(window, cx)),
            Menu::Settings => {
                let on_view = move |_: &mut Window, cx: &mut gpui_kit::App| {
                    shell.update(cx, |shell, cx| shell.show(Menu::History, cx));
                };
                self.settings
                    .update(cx, |screen, cx| screen.main(on_view, cx))
            }
            menu @ (Menu::Flows | Menu::Nfts | Menu::LoadTest | Menu::Mcp) => div()
                .flex()
                .size_full()
                .child(soon(menu, cx))
                .into_any_element(),
        }
    }

    fn working(
        &self,
        root: WorkspaceRoot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let top_bar = self.top_bar(root, cx);
        let width = self.room_of_the_sidebar(cx);
        let side = width.map(|_| self.side(window, cx));
        let main = self.main(window, cx);
        let handle = width.map(|_| {
            self.sidebar.update(cx, |sidebar, cx| {
                sidebar.handle(0., window, cx).into_any_element()
            })
        });
        let dev_tools = self
            .dev_tools
            .read(cx)
            .is_open()
            .then(|| self.dev_tools.clone());
        let waiting = self.workspace.waiting_for_you;
        let shell = cx.entity();
        let rail = self.rail.update(cx, |rail, cx| {
            rail.draw(
                self.menu,
                move |menu| if menu == Menu::Mcp { waiting } else { 0 },
                move |menu, _, cx| shell.update(cx, |shell, cx| shell.show(menu, cx)),
                window,
                cx,
            )
        });
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .child(top_bar)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(rail)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(
                                div()
                                    .relative()
                                    .flex()
                                    .flex_1()
                                    .min_h_0()
                                    .children(width.zip(side).map(|(width, side)| {
                                        div()
                                            .id("sidebar")
                                            .test_support()
                                            .flex_none()
                                            .w(px(width))
                                            .h_full()
                                            .overflow_y_scroll()
                                            .px(px(8.))
                                            .py(px(10.))
                                            .border_r_1()
                                            .border_color(tokens.line)
                                            .child(side)
                                    }))
                                    .child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .min_w_0()
                                            .h_full()
                                            .bg(tokens.panel)
                                            .children(panel_backdrop(look(cx)))
                                            .child(div().relative().size_full().child(main)),
                                    )
                                    .children(handle),
                            )
                            .children(dev_tools),
                    ),
            )
            .into_any_element()
    }
}

fn panel_backdrop(look: &Look) -> Option<AnyElement> {
    look.panel.clone().map(|panel| painted(panel, 0., 0.))
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx);
        let footer = Footer::new(self.outbox.clone(), self.version.clone());
        let (content, footer) = match self.workspace.root.clone().filter(|_| !self.is_choosing) {
            Some(root) => {
                let shell = cx.entity();
                let on_version = move |_: &mut Window, cx: &mut gpui_kit::App| {
                    shell.update(cx, |shell, cx| {
                        shell.show_settings(SettingsPage::General, cx);
                    });
                };
                let toggling = cx.entity();
                let on_dev_tools = move |_: &mut Window, cx: &mut gpui_kit::App| {
                    toggling.update(cx, |shell, cx| shell.toggle_dev_tools(cx));
                };
                let is_open = self.dev_tools.read(cx).is_open();
                let footer = footer
                    .in_workspace(self.branches.clone(), self.cookies.clone(), on_version)
                    .dev_tools(is_open, on_dev_tools);
                (self.working(root, window, cx), footer)
            }
            None => (self.chooser.clone().into_any_element(), footer),
        };
        let above_the_footer = div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(content)
            .child(self.toasts.clone());
        let question = self
            .leaving
            .as_ref()
            .map(|(leaving, focus)| leave_modal(leaving, focus, &self.outbox, cx));
        let asked = self
            .request
            .update(cx, |screen, cx| screen.question(window, cx));
        let context = if self.is_at(Menu::Request) || self.request.read(cx).has_modal() {
            "Pirap PirapRequest"
        } else {
            "Pirap"
        };
        let look = look(cx);
        let backdrop = painted(look.window.clone(), 0., 1.);
        let edge =
            (look.scheme == Scheme::Dark && !window.is_fullscreen()).then(|| rim(WINDOW_RADIUS));
        let shine = (look.scheme == Scheme::Light).then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(1.))
                .bg(tokens.glass_edge)
        });
        div()
            .id("pirap")
            .key_context(context)
            .track_focus(&self.root)
            .relative()
            .size_full()
            .overflow_hidden()
            .font(text_font())
            .text_size(px(TEXT_SIZE))
            .line_height(relative(LINE_HEIGHT))
            .text_color(tokens.ink)
            .on_action(cx.listener(|shell, action: &ShowMenuAt, _, cx| {
                shell.show_menu_at(action.0, cx);
            }))
            .on_action(cx.listener(|shell, _: &OpenSettings, _, cx| {
                shell.show(Menu::Settings, cx);
            }))
            .on_action(cx.listener(|shell, _: &About, _, cx| {
                shell.show_settings(SettingsPage::General, cx);
            }))
            .on_action(cx.listener(|shell, _: &OpenSearch, window, cx| {
                shell.toggle_search(window, cx);
            }))
            .on_action(cx.listener(|shell, _: &ToggleSidebar, _, cx| shell.toggle_sidebar(cx)))
            .on_action(cx.listener(|shell, _: &ToggleDevTools, _, cx| shell.toggle_dev_tools(cx)))
            .on_action(cx.listener(|shell, _: &OpenFolder, _, cx| shell.open_folder(cx)))
            .on_action(cx.listener(|shell, _: &NewRequest, _, cx| {
                shell.in_the_requests(cx, |requests, cx| requests.create(cx));
            }))
            .on_action(cx.listener(|shell, _: &NextTab, _, cx| {
                shell.in_the_requests(cx, |requests, cx| requests.step_tab(1, cx));
            }))
            .on_action(cx.listener(|shell, _: &PreviousTab, _, cx| {
                shell.in_the_requests(cx, |requests, cx| requests.step_tab(-1, cx));
            }))
            .on_action(cx.listener(|shell, _: &SendRequest, _, cx| {
                shell.in_the_requests(cx, |requests, cx| requests.send_now(cx));
            }))
            .on_action(cx.listener(|shell, _: &SaveDocument, window, cx| {
                shell.save_what_is_shown(window, cx);
            }))
            .on_action(cx.listener(|shell, _: &StopRequest, _, cx| {
                if shell.request.read(cx).is_asking_for_a_send() {
                    shell
                        .request
                        .update(cx, |requests, cx| requests.stop_now(StoppedBy::TheKey, cx));
                } else {
                    shell.in_the_requests(cx, |requests, cx| {
                        requests.stop_now(StoppedBy::TheKey, cx);
                    });
                }
            }))
            .on_action(cx.listener(|shell, _: &CloseTab, _, cx| shell.close_tab(cx)))
            .on_action(cx.listener(|shell, _: &CloseWindow, _, cx| {
                shell.outbox.send(Command::LeaveApp, cx);
            }))
            .on_action(cx.listener(|shell, _: &Quit, _, cx| {
                shell.outbox.send(Command::LeaveApp, cx);
            }))
            .on_action(|_: &Minimize, window, _| window.minimize_window())
            .on_action(|_: &Zoom, window, _| window.zoom_window())
            .child(backdrop)
            .children(shine)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .size_full()
                    .child(above_the_footer)
                    .child(footer),
            )
            .children(edge)
            .children(asked)
            .children(question)
    }
}
