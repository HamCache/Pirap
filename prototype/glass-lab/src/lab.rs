use std::rc::Rc;

use gpui_kit::component::input::{Editor, EditorState, TabSize};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClickEvent, Context, ElementId, Entity, FontWeight, MouseButton, NativeView, Rgba,
    Role, SharedString, UniformListScrollHandle, Window, div, linear_color_stop, linear_gradient,
    point, px, uniform_list,
};
use gpui_kit_assets::IconName;

use crate::flow::{self, Canvas};
use crate::glass::{self, Material};
use crate::script::{self, PmCompletions};
use crate::tokens::{self, MONO, Scheme, Tokens, alpha};
use crate::visualizer::{self, Isolation, Visualizer};

pub const FLOWS: [&str; 2] = ["Checkout to payment", "Refund"];
const ROW_COUNT: usize = 1_000;
pub const ROW_HEIGHT: f32 = 30.;
pub const WINDOW_RADIUS: f32 = 16.;

gpui_kit_assets::icon_assets!(
    pub LabIcons,
    [
        Send, Workflow, ShieldCheck, ChartLine, Clock, SlidersHorizontal, Plug, Folder,
        GitBranch, Search, Globe, Sun, Moon, Plus, Download, ChevronDown, Settings, Layers, Split
    ]
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Request,
    Flows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseTab {
    Body,
    Visualize,
}

pub struct Lab {
    pub scheme: Scheme,
    pub material: Material,
    pub page: Page,
    pub response: ResponseTab,
    pub editor: Entity<EditorState>,
    pub canvas: Entity<Canvas>,
    pub list: UniformListScrollHandle,
    pub visualizer: Option<Visualizer>,
    selected: usize,
    liquid: Option<NativeView>,
}

impl Lab {
    pub fn new(
        scheme: Scheme,
        material: Material,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        tokens::apply(scheme, cx);
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language("javascript")
                .line_number(true)
                .folding(false)
                .tab_size(TabSize {
                    tab_size: 2,
                    hard_tabs: false,
                })
                .default_value(script::SAMPLE);
            state.lsp_mut().completion_provider = Some(Rc::new(PmCompletions));
            state.lsp_mut().completion_menu.max_width = px(360.);
            state
        });
        let canvas = cx.new(|cx| flow::canvas(scheme, cx));
        let mut lab = Self {
            scheme,
            material: Material::Blur,
            page,
            response: ResponseTab::Body,
            editor,
            canvas,
            list: UniformListScrollHandle::new(),
            visualizer: None,
            selected: 1,
            liquid: None,
        };
        lab.set_material(material, window, cx);
        lab
    }

    pub fn set_scheme(&mut self, scheme: Scheme, cx: &mut Context<Self>) {
        self.scheme = scheme;
        tokens::apply(scheme, cx);
        self.canvas
            .update(cx, |canvas, cx| flow::set_scheme(canvas, scheme, cx));
        cx.notify();
    }

    pub fn set_material(
        &mut self,
        material: Material,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.liquid = match material {
            Material::Blur => None,
            Material::Liquid => match glass::liquid_glass(window, cx) {
                Ok(view) => Some(view),
                Err(error) => {
                    eprintln!("Liquid Glass is not available: {error:#}");
                    None
                }
            },
        };
        self.material = match self.liquid {
            Some(_) => Material::Liquid,
            None => Material::Blur,
        };
        window.set_background_appearance(self.material.window_background());
        cx.notify();
    }

    pub fn show_visualizer(
        &mut self,
        html: &str,
        isolation: Isolation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.response = ResponseTab::Visualize;
        self.visualizer = match Visualizer::new(html, isolation, window, cx) {
            Ok(visualizer) => Some(visualizer),
            Err(error) => {
                eprintln!("the webview did not start: {error:#}");
                None
            }
        };
        cx.notify();
    }

    fn top_bar(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_icon = match self.scheme {
            Scheme::Light => IconName::Moon,
            Scheme::Dark => IconName::Sun,
        };
        div()
            .id("top-bar")
            .h(px(52.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(90.))
            .pr(px(14.))
            .border_b_1()
            .border_color(tokens.line)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            .child(
                pill("workspace", tokens, Some(IconName::Folder), "axum-shop")
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(pill(
                "branch",
                tokens,
                Some(IconName::GitBranch),
                "feat/checkout",
            ))
            .child(div().flex_1())
            .child(
                pill("search", tokens, Some(IconName::Search), "Search")
                    .w(px(240.))
                    .child(div().flex_1())
                    .child(div().text_color(tokens.muted).child("⌘K")),
            )
            .child(
                pill(
                    "material",
                    tokens,
                    Some(IconName::Layers),
                    self.material.label(),
                )
                .on_click(cx.listener(|lab, _: &ClickEvent, window, cx| {
                    let next = match lab.material {
                        Material::Blur => Material::Liquid,
                        Material::Liquid => Material::Blur,
                    };
                    lab.set_material(next, window, cx);
                })),
            )
            .child(pill(
                "environment",
                tokens,
                Some(IconName::SlidersHorizontal),
                "dev",
            ))
            .child(pill("language", tokens, Some(IconName::Globe), "EN"))
            .child(
                pill("theme", tokens, Some(theme_icon), "")
                    .role(Role::Button)
                    .aria_label("Change theme")
                    .on_click(cx.listener(|lab, _: &ClickEvent, _, cx| {
                        lab.set_scheme(lab.scheme.toggled(), cx);
                    })),
            )
    }

    fn rail(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |icon: IconName, label: &'static str, active: bool| {
            div()
                .id(label)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.))
                .py(px(8.))
                .rounded(px(10.))
                .text_size(px(11.5))
                .text_color(if active { tokens.accent } else { tokens.ink })
                .cursor_pointer()
                .when(active, |item| {
                    item.bg(selected_background(tokens))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .hover(|item| item.bg(tokens.control))
                .child(Icon::from(icon).size(px(20.)))
                .child(label)
        };
        div()
            .w(px(84.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(6.))
            .py(px(10.))
            .border_r_1()
            .border_color(tokens.line)
            .child(
                item(IconName::Send, "Request", self.page == Page::Request).on_click(cx.listener(
                    |lab, _: &ClickEvent, _, cx| {
                        lab.page = Page::Request;
                        cx.notify();
                    },
                )),
            )
            .child(
                item(IconName::Workflow, "Flows", self.page == Page::Flows).on_click(cx.listener(
                    |lab, _: &ClickEvent, _, cx| {
                        lab.page = Page::Flows;
                        cx.notify();
                    },
                )),
            )
            .child(item(IconName::ShieldCheck, "NFTs", false))
            .child(item(IconName::ChartLine, "Load test", false))
            .child(item(IconName::Clock, "History", false))
            .child(item(IconName::SlidersHorizontal, "Environment", false))
            .child(item(IconName::Plug, "MCP", false))
    }

    fn sidebar(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = *tokens;
        let selected = self.selected;
        let lab = cx.entity();
        side_frame(&tokens)
            .child(
                side_buttons()
                    .child(button("new", &tokens, Some(IconName::Plus), "New").flex_1())
                    .child(button("import", &tokens, Some(IconName::Download), "Import").flex_1()),
            )
            .child(side_heading("Collections", &tokens))
            .child(
                uniform_list("collections", ROW_COUNT, move |range, _, _| {
                    range
                        .map(|index| {
                            let lab = lab.clone();
                            row(index, index == selected, &tokens).on_click(move |_, _, cx| {
                                lab.update(cx, |lab, cx| {
                                    lab.selected = index;
                                    cx.notify();
                                });
                            })
                        })
                        .collect()
                })
                .track_scroll(&self.list)
                .flex_1()
                .px(px(8.)),
            )
    }

    fn flow_sidebar(&self, tokens: &Tokens) -> impl IntoElement {
        side_frame(tokens)
            .child(
                side_buttons()
                    .child(button("new-flow", tokens, Some(IconName::Plus), "New flow").flex_1()),
            )
            .child(side_heading("Flows", tokens))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px(px(8.))
                    .children(FLOWS.iter().enumerate().map(|(index, name)| {
                        side_row(("flow", index), index == 0, tokens)
                            .pl(px(8.))
                            .child(div().flex_1().truncate().child(*name))
                    })),
            )
    }

    fn request_page(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(tab_strip(tokens))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(16.))
                    .pt(px(12.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Create order"),
                    )
                    .child(div().text_color(tokens.muted).child("Orders"))
                    .child(
                        div()
                            .px(px(9.))
                            .py(px(2.))
                            .rounded_full()
                            .bg(tokens.amber_bg)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.amber)
                            .child("Draft, 2 edits"),
                    )
                    .child(div().flex_1())
                    .child(button("changes", tokens, None, "View changes"))
                    .child(button("restore", tokens, None, "Restore"))
                    .child(
                        button("save", tokens, None, "Save")
                            .border_color(tokens.accent)
                            .text_color(tokens.accent),
                    ),
            )
            .child(url_bar(tokens))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .border_t_1()
                    .border_color(tokens.line)
                    .child(self.script_side(tokens))
                    .child(self.response_side(tokens, cx)),
            )
    }

    fn script_side(&self, tokens: &Tokens) -> impl IntoElement {
        div()
            .w(gpui_kit::relative(0.52))
            .flex_none()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(tokens.line)
            .child(
                div()
                    .flex()
                    .gap(px(20.))
                    .px(px(18.))
                    .border_b_1()
                    .border_color(tokens.line)
                    .children(
                        ["Params", "Auth", "Headers", "Body"].map(|name| tab(name, false, tokens)),
                    )
                    .child(tab("Script", true, tokens))
                    .children(["Settings", "Docs"].map(|name| tab(name, false, tokens))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(16.))
                    .py(px(10.))
                    .child(div().text_color(tokens.muted).child("Pre-request"))
                    .child(
                        div()
                            .px(px(9.))
                            .py(px(3.))
                            .rounded(px(6.))
                            .bg(tokens.tint)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.accent)
                            .child("Post-response"),
                    )
                    .child(div().flex_1())
                    .child("Insert snippet"),
            )
            .child(
                div().flex_1().min_h_0().py(px(8.)).bg(tokens.sunk).child(
                    Editor::new(&self.editor)
                        .appearance(false)
                        .bordered(false)
                        .aria_label("Post-response script")
                        .line_height(gpui_kit::relative(1.75))
                        .h(gpui_kit::relative(1.)),
                ),
            )
    }

    fn response_side(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match (self.response, &self.visualizer) {
            (ResponseTab::Visualize, Some(visualizer)) => div()
                .size_full()
                .child(visualizer.view.clone().into_element().size_full())
                .into_any_element(),
            (ResponseTab::Visualize, None) => div()
                .p(px(16.))
                .text_color(tokens.muted)
                .child("The webview did not start.")
                .into_any_element(),
            (ResponseTab::Body, _) => json_body(tokens),
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .px(px(16.))
                    .pt(px(9.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.green)
                            .child("201 Created"),
                    )
                    .child(div().text_color(tokens.muted).child("84 ms"))
                    .child(div().text_color(tokens.muted).child("312 B")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(20.))
                    .px(px(16.))
                    .border_b_1()
                    .border_color(tokens.line)
                    .child(
                        tab("Response body", self.response == ResponseTab::Body, tokens).on_click(
                            cx.listener(|lab, _: &ClickEvent, _, cx| {
                                lab.response = ResponseTab::Body;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        tab("Visualize", self.response == ResponseTab::Visualize, tokens).on_click(
                            cx.listener(|lab, _: &ClickEvent, window, cx| {
                                lab.show_visualizer(
                                    visualizer::SAMPLE,
                                    Isolation::Sealed,
                                    window,
                                    cx,
                                );
                            }),
                        ),
                    )
                    .child(tab("Cookies", false, tokens))
                    .child(tab("Tests 1/1", false, tokens)),
            )
            .child(div().flex_1().min_h_0().child(body))
    }

    fn flows_page(&self, tokens: &Tokens) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(16.))
                    .py(px(12.))
                    .border_b_1()
                    .border_color(tokens.line)
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Checkout to payment"),
                    )
                    .child(div().flex_1())
                    .child(button("add-box", tokens, Some(IconName::Plus), "Add box"))
                    .child(primary_button("run-flow", tokens, "Run flow")),
            )
            .child(div().flex_1().min_h_0().child(self.canvas.clone()))
    }
}

impl Render for Lab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.scheme.tokens();
        let page = match self.page {
            Page::Request => self.request_page(&tokens, cx).into_any_element(),
            Page::Flows => self.flows_page(&tokens).into_any_element(),
        };
        let sidebar = match self.page {
            Page::Request => self.sidebar(&tokens, cx).into_any_element(),
            Page::Flows => self.flow_sidebar(&tokens).into_any_element(),
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .text_size(px(13.))
            .text_color(tokens.ink)
            .children(
                self.liquid
                    .clone()
                    .map(|view| view.into_element().absolute().inset_0()),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .child(glass::tint(self.scheme)),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(self.top_bar(&tokens, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .child(self.rail(&tokens, cx))
                            .child(sidebar)
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .bg(tokens.panel)
                                    .children(glass::panel_glow(self.scheme))
                                    .child(page),
                            ),
                    ),
            )
            .child(glass::rim(&tokens, WINDOW_RADIUS))
    }
}

fn selected_background(tokens: &Tokens) -> gpui_kit::Background {
    linear_gradient(
        100.,
        linear_color_stop(tokens.selected.0, 0.),
        linear_color_stop(tokens.selected.1, 1.),
    )
}

fn pill(
    id: &'static str,
    tokens: &Tokens,
    icon: Option<IconName>,
    label: impl Into<SharedString>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .h(px(30.))
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(10.))
        .rounded(px(9.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.control)
        .cursor_pointer()
        .hover(|pill| pill.border_color(tokens.accent))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(icon.map(|icon| Icon::from(icon).small()))
        .when(!label.is_empty(), |pill| pill.child(label))
}

fn button(
    id: impl Into<ElementId>,
    tokens: &Tokens,
    icon: Option<IconName>,
    label: &'static str,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let id = id.into();
    let name = id.clone();
    div()
        .id(id)
        .debug_selector(move || name.to_string())
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .px(px(13.))
        .rounded(px(8.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.control)
        .cursor_pointer()
        .hover(|button| button.border_color(tokens.accent))
        .children(icon.map(|icon| Icon::from(icon).small()))
        .child(label)
}

fn primary_button(id: &'static str, tokens: &Tokens, label: &'static str) -> impl IntoElement {
    button(id, tokens, Some(IconName::Send), label)
        .border_0()
        .bg(linear_gradient(
            115.,
            linear_color_stop(tokens.primary.0, 0.),
            linear_color_stop(tokens.primary.1, 1.),
        ))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tokens.on_accent)
}

fn tab(label: &'static str, active: bool, tokens: &Tokens) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(label)
        .py(px(9.))
        .border_b_2()
        .border_color(if active {
            tokens.accent.into()
        } else {
            gpui_kit::transparent_black()
        })
        .text_color(if active { tokens.ink } else { tokens.muted })
        .when(active, |tab| tab.font_weight(FontWeight::SEMIBOLD))
        .cursor_pointer()
        .child(label)
}

fn method(name: &'static str, tokens: &Tokens) -> impl IntoElement {
    let color: Rgba = match name {
        "GET" => tokens.accent,
        "POST" => tokens.amber,
        "PUT" => tokens.violet,
        "DEL" => tokens.red,
        _ => tokens.green,
    };
    div()
        .w(px(36.))
        .flex_none()
        .font_family(MONO)
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(color)
        .child(name)
}

const REQUESTS: [(&str, &str); 7] = [
    ("GET", "List orders"),
    ("POST", "Create order"),
    ("PUT", "Update order"),
    ("DEL", "Cancel order"),
    ("GET", "Receipt"),
    ("SSE", "Order events"),
    ("WS", "Shop chat"),
];

fn side_frame(tokens: &Tokens) -> gpui_kit::Div {
    div()
        .w(px(238.))
        .flex_none()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(tokens.line)
}

fn side_buttons() -> gpui_kit::Div {
    div().flex().gap(px(8.)).px(px(8.)).pt(px(10.))
}

fn side_heading(label: &'static str, tokens: &Tokens) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(16.))
        .pt(px(16.))
        .pb(px(5.))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tokens.muted)
        .child(label)
        .child(div().flex_1().h(px(1.)).bg(tokens.line))
}

fn side_row(
    id: impl Into<ElementId>,
    selected: bool,
    tokens: &Tokens,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let id = id.into();
    let name = id.clone();
    div()
        .id(id)
        .debug_selector(move || name.to_string())
        .relative()
        .h(px(ROW_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .pr(px(8.))
        .rounded(px(7.))
        .overflow_hidden()
        .cursor_pointer()
        .hover(|row| row.bg(tokens.control))
        .when(selected, |row| {
            row.bg(selected_background(tokens))
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .w(px(3.))
                        .bg(tokens.accent),
                )
        })
}

fn row(index: usize, selected: bool, tokens: &Tokens) -> gpui_kit::Stateful<gpui_kit::Div> {
    let (verb, name) = REQUESTS[index % REQUESTS.len()];
    side_row(("row", index), selected, tokens)
        .pl(px(20.))
        .child(method(verb, tokens))
        .child(div().flex_1().truncate().child(name))
        .child(
            div()
                .text_size(px(11.))
                .text_color(tokens.muted)
                .child(SharedString::from((index + 1).to_string())),
        )
}

fn tab_strip(tokens: &Tokens) -> impl IntoElement {
    let entry = |verb, name, active: bool| {
        div()
            .h(px(40.))
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(12.))
            .border_t_2()
            .border_color(if active {
                tokens.accent.into()
            } else {
                gpui_kit::transparent_black()
            })
            .when(active, |entry| {
                entry.bg(tokens.panel).font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |entry| entry.text_color(tokens.muted))
            .child(method(verb, tokens))
            .child(name)
    };
    div()
        .h(px(41.))
        .flex_none()
        .flex()
        .px(px(8.))
        .bg(tokens.sunk)
        .border_b_1()
        .border_color(tokens.line)
        .child(entry("POST", "Create order", true))
        .child(entry("WS", "Shop chat", false))
        .child(entry("GET", "New request", false))
}

fn url_bar(tokens: &Tokens) -> impl IntoElement {
    div()
        .mx(px(16.))
        .my(px(12.))
        .h(px(44.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .pl(px(18.))
        .pr(px(5.))
        .rounded(px(10.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.sunk)
        .child(method("POST", tokens))
        .child(Icon::from(IconName::ChevronDown).small())
        .child(
            div()
                .flex()
                .flex_1()
                .font_family(MONO)
                .text_size(px(14.))
                .child(
                    div()
                        .px(px(3.))
                        .rounded(px(4.))
                        .bg(tokens.tint)
                        .text_color(tokens.accent)
                        .child("{{base_url}}"),
                )
                .child("/orders"),
        )
        .child(primary_button("send", tokens, "Send"))
}

fn json_body(tokens: &Tokens) -> AnyElement {
    let key = tokens.violet;
    let lines: [(&str, &str, &str, Rgba); 9] = [
        ("{", "", "", tokens.ink),
        ("  ", "\"id\"", "1042", tokens.amber),
        ("  ", "\"status\"", "\"pending\"", tokens.green),
        ("  ", "\"total\"", "59000", tokens.amber),
        ("  ", "\"items\"", "[", tokens.ink),
        (
            "    { \"sku\": \"SEED-1KG\", \"qty\": 2 }",
            "",
            "",
            tokens.ink,
        ),
        ("  ],", "", "", tokens.ink),
        (
            "  ",
            "\"created_at\"",
            "\"2026-12-30T09:14:02Z\"",
            tokens.green,
        ),
        ("}", "", "", tokens.ink),
    ];
    div()
        .size_full()
        .py(px(12.))
        .font_family(MONO)
        .line_height(px(22.75))
        .children(
            lines
                .into_iter()
                .enumerate()
                .map(|(index, (lead, name, value, color))| {
                    div()
                        .flex()
                        .child(
                            div()
                                .w(px(38.))
                                .pr(px(14.))
                                .text_right()
                                .text_color(alpha(tokens.muted, 0.9))
                                .child(SharedString::from((index + 1).to_string())),
                        )
                        .child(SharedString::from(lead.replace(' ', "\u{a0}")))
                        .when(!name.is_empty(), |line| {
                            line.child(div().text_color(key).child(name))
                                .child(":\u{a0}")
                                .child(div().text_color(color).child(value))
                        })
                }),
        )
        .into_any_element()
}

pub fn scroll_list(lab: &Lab, share: f32) {
    let distance = ROW_COUNT as f32 * ROW_HEIGHT;
    let handle = lab.list.0.borrow().base_handle.clone();
    let max = f32::from(handle.max_offset().y).min(distance);
    handle.set_offset(point(px(0.), px(-max * share)));
}

pub fn first_row(lab: &Lab) -> f32 {
    -f32::from(lab.list.0.borrow().base_handle.offset().y) / ROW_HEIGHT
}
