use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, Role, SharedString, Toggled, Window, div, px};
use pirap_components::{Named as _, Press, tip, words};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::screens::{BranchPanel, CookiePanel};
use crate::shared::{Command, Outbox};

pub const FOOTER_HEIGHT: f32 = 30.;
const TEXT_SIZE: f32 = 12.;
const PADDING: f32 = 9.;

type OnVersion = Box<dyn Fn(&mut Window, &mut App)>;
type OnDevTools = Box<dyn Fn(&mut Window, &mut App)>;

struct InWorkspace {
    branches: Entity<BranchPanel>,
    cookies: Entity<CookiePanel>,
    on_version: OnVersion,
}

#[derive(IntoElement)]
pub struct Footer {
    outbox: Outbox,
    version: SharedString,
    in_workspace: Option<InWorkspace>,
    dev_tools: Option<(bool, OnDevTools)>,
}

impl Footer {
    pub fn new(outbox: Outbox, version: SharedString) -> Self {
        Self {
            outbox,
            version,
            in_workspace: None,
            dev_tools: None,
        }
    }

    pub fn in_workspace(
        mut self,
        branches: Entity<BranchPanel>,
        cookies: Entity<CookiePanel>,
        on_version: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.in_workspace = Some(InWorkspace {
            branches,
            cookies,
            on_version: Box::new(on_version),
        });
        self
    }

    pub fn dev_tools(
        mut self,
        is_open: bool,
        on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.dev_tools = Some((is_open, Box::new(on_toggle)));
        self
    }
}

pub fn footer_button(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Press {
    let tint = tokens(cx).tint;
    Press::new(id, label)
        .radius(6.)
        .ring_inside()
        .min_h(px(24.))
        .px(px(PADDING))
        .gap(px(6.))
        .text_size(px(TEXT_SIZE))
        .hover(move |style| style.bg(tint))
}

fn github_button(outbox: Outbox, cx: &App) -> impl IntoElement {
    let label = Msg::FooterGithub.text(cx);
    footer_button("github", label.clone(), cx)
        .flex_none()
        .tooltip(tip(label))
        .on_click(move |_, _, cx| outbox.send(Command::OpenRepository, cx))
        .child(Icon::GitHub.sized(15.).text_color(tokens(cx).ink))
}

fn version_button(version: &SharedString, on_click: OnVersion, cx: &App) -> impl IntoElement {
    let about = Msg::FooterVersion.text(cx);
    footer_button("version", format!("{version}. {about}"), cx)
        .flex_none()
        .text_color(tokens(cx).muted)
        .tooltip(tip(about))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(words(version.clone()))
}

fn dev_tools_button(is_open: bool, on_click: OnDevTools, cx: &App) -> impl IntoElement {
    let tokens = tokens(cx);
    let label = Msg::DevToolsOpen.text(cx);
    footer_button("dev-tools-button", label.clone(), cx)
        .flex_none()
        .aria_toggled(if is_open {
            Toggled::True
        } else {
            Toggled::False
        })
        .when(is_open, |button| button.bg(tokens.tint))
        .tooltip(tip("\u{2325}\u{2318}I"))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(Icon::Terminal.sized(15.).text_color(tokens.ink))
        .child(words(label))
}

fn plain_version(version: SharedString, cx: &App) -> impl IntoElement {
    words(version)
        .flex_none()
        .px(px(PADDING))
        .text_size(px(TEXT_SIZE))
        .text_color(tokens(cx).muted)
}

impl RenderOnce for Footer {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let version = SharedString::from(format!("v{}", self.version));
        let (branches, cookies, version) = match self.in_workspace {
            Some(InWorkspace {
                branches,
                cookies,
                on_version,
            }) => {
                let version = version_button(&version, on_version, cx).into_any_element();
                (Some(branches), Some(cookies), version)
            }
            None => (None, None, plain_version(version, cx).into_any_element()),
        };
        div()
            .id("footer")
            .test_support()
            .role(Role::ContentInfo)
            .named(Msg::FooterLabel.text(cx))
            .flex()
            .flex_none()
            .items_center()
            .h(px(FOOTER_HEIGHT))
            .gap(px(4.))
            .px(px(8.))
            .border_t_1()
            .border_color(tokens(cx).line)
            .children(branches)
            .child(github_button(self.outbox, cx))
            .child(div().flex_1())
            .children(cookies)
            .children(
                self.dev_tools
                    .map(|(is_open, on_toggle)| dev_tools_button(is_open, on_toggle, cx)),
            )
            .child(version)
    }
}
