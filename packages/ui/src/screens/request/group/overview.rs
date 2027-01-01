use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, Rgba, Subscription,
    Window, div, px, relative,
};
use pirap_components::{Field, Mark, Press, code, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use crate::screens::request::RequestScreen;
use crate::screens::request::model::{GroupPage, Page, RequestChange, RequestCommand};
use crate::screens::request::sections::{Shown, Tab};

const WIDEST: f32 = 340.;
const NARROWEST: f32 = 220.;
const SHARE: f32 = 0.38;
const LINE: f32 = 22.;

pub(super) struct Overview {
    typing: Option<Typing>,
    change: FocusHandle,
}

struct Typing {
    input: Entity<InputState>,
    before: String,
    _events: Subscription,
}

pub(in crate::screens::request) fn folder_in_the_workspace(path: &DocPath) -> String {
    format!("pirap/{}", path.directory())
}

pub(super) fn beside_each_other(facts: AnyElement, docs: AnyElement) -> AnyElement {
    div()
        .size_full()
        .min_h_0()
        .flex()
        .child(facts)
        .child(div().flex_1().min_w_0().h_full().child(docs))
        .into_any_element()
}

fn version_of(page: &Page) -> &str {
    page.group.as_ref().map_or("", |page| &page.group.version)
}

impl Tab for Overview {
    fn mark(_: &Page) -> Mark {
        Mark::Nothing
    }

    fn new(_: &Page, _: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            typing: None,
            change: cx.focus_handle(),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        let Some(typing) = &self.typing else {
            return;
        };
        let version = version_of(page).to_owned();
        typing.input.update(cx, |input, cx| {
            if input.value().trim() != version {
                input.set_value(version, window, cx);
            }
        });
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        _: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let page = shown.page;
        let Some(group) = &page.group else {
            return div().into_any_element();
        };
        let tokens = tokens(cx);
        div()
            .id("group-facts")
            .flex_none()
            .w(relative(SHARE))
            .min_w(px(NARROWEST))
            .max_w(px(WIDEST))
            .h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(16.))
            .px(px(16.))
            .py(px(18.))
            .border_r_1()
            .border_color(tokens.line)
            .child(fact(
                (Icon::Folder, tokens.accent),
                &Msg::GroupLocation,
                location(&page.item.path, cx),
                cx,
            ))
            .child(fact(
                (Icon::Tag, tokens.amber),
                &Msg::GroupVersion,
                [self.version(version_of(page), cx)],
                cx,
            ))
            .child(fact(
                (Icon::Sliders, tokens.green),
                &Msg::GroupEnvironments,
                environments(group, cx),
                cx,
            ))
            .child(fact(
                (Icon::Send, tokens.violet),
                &Msg::GroupRequests,
                [requests(group, cx)],
                cx,
            ))
            .into_any_element()
    }
}

fn fact(
    (icon, color): (Icon, Rgba),
    title: &Msg,
    lines: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> AnyElement {
    let tokens = tokens(cx);
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(40.))
                .rounded(px(9.))
                .border_1()
                .border_color(tokens.line)
                .bg(tokens.sunk)
                .child(icon.sized(16.).text_color(color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_start()
                .text_color(tokens.muted)
                .child(
                    words(title.text(cx))
                        .text_color(tokens.ink)
                        .font_weight(FontWeight::BOLD),
                )
                .children(lines),
        )
        .into_any_element()
}

fn link(id: &'static str, text: &Msg, spoken: &Msg, cx: &App) -> Press {
    Press::new(id, spoken.text(cx))
        .radius(4.)
        .flex_none()
        .min_h(px(LINE))
        .text_color(tokens(cx).accent)
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|style| style.underline())
        .child(words(text.text(cx)))
}

fn location(path: &DocPath, cx: &mut Context<RequestScreen>) -> [AnyElement; 2] {
    let shown = path.clone();
    let folder = folder_in_the_workspace(path);
    [
        code(format!("{folder}/"))
            .w_full()
            .text_color(tokens(cx).ink)
            .into_any_element(),
        link(
            "group-show-in-finder",
            &Msg::CommonShowInFinder,
            &Msg::CommonShowInFinder,
            cx,
        )
        .on_click(cx.listener(move |screen, _, _, cx| {
            screen.send(RequestCommand::ShowInFinder(shown.clone()), cx);
        }))
        .into_any_element(),
    ]
}

fn environments(page: &GroupPage, cx: &mut Context<RequestScreen>) -> [AnyElement; 2] {
    let counts = page.around.counts;
    let count = digits(counts.environments as u64);
    let variables = match counts.variables {
        0 => Msg::GroupVariablesNone,
        count => Msg::GroupVariablesHere {
            count: digits(count as u64),
        },
    };
    [
        link(
            "group-environments",
            &Msg::GroupEnvironmentsShared {
                count: count.clone(),
            },
            &Msg::GroupEnvironmentsAbout { count },
            cx,
        )
        .on_click(cx.listener(|screen, _, _, cx| {
            screen.send(RequestCommand::OpenEnvironment, cx);
        }))
        .into_any_element(),
        words(variables.text(cx)).into_any_element(),
    ]
}

fn requests(page: &GroupPage, cx: &App) -> AnyElement {
    let counts = page.around.counts;
    if counts.requests + counts.folders == 0 {
        return words(Msg::GroupRequestsNone.text(cx)).into_any_element();
    }
    let requests = Msg::GroupRequestsCount {
        count: digits(counts.requests as u64),
    };
    let folders = (counts.folders > 0).then(|| {
        let folders = Msg::GroupFoldersCount {
            count: digits(counts.folders as u64),
        };
        format!(", {}", folders.text(cx))
    });
    let folders = folders.unwrap_or_default();
    words(format!("{}{folders}", requests.text(cx))).into_any_element()
}

impl Overview {
    fn version(&self, version: &str, cx: &mut Context<RequestScreen>) -> AnyElement {
        if let Some(typing) = &self.typing {
            return version_field(typing, cx);
        }
        let (shown, text, spoken) = if version.is_empty() {
            (
                words(Msg::GroupVersionNone.text(cx)),
                Msg::GroupVersionSet,
                Msg::GroupVersionSetAbout,
            )
        } else {
            (
                code(version.to_owned()).text_color(tokens(cx).ink),
                Msg::GroupVersionChange,
                Msg::GroupVersionChangeAbout,
            )
        };
        div()
            .w_full()
            .h(px(LINE))
            .flex()
            .items_center()
            .gap(px(6.))
            .child(shown.min_w_0().truncate())
            .child(
                link("group-version-change", &text, &spoken, cx)
                    .focus(&self.change)
                    .on_click(
                        cx.listener(|screen, _, window, cx| screen.type_the_version(window, cx)),
                    ),
            )
            .into_any_element()
    }
}

fn version_field(typing: &Typing, cx: &mut Context<RequestScreen>) -> AnyElement {
    let field = Field::new("group-version", Msg::GroupVersion.text(cx), &typing.input).code();
    div()
        .w_full()
        .h(px(LINE))
        .flex()
        .items_center()
        .on_key_down(cx.listener(|screen, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                screen.bring_the_version_back(window, cx);
            }
        }))
        .child(field.w(px(160.)).min_h(px(LINE)).h(px(LINE)).px(px(7.)))
        .into_any_element()
}

impl RequestScreen {
    fn overview_tab(&mut self) -> Option<&mut Overview> {
        self.editor.as_mut()?.group.overview.as_mut()
    }

    pub(in crate::screens::request) fn preview_the_version(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_group_tab(super::GroupTab::Overview, window, cx);
        if let (Some(page), Some(editor)) = (&self.model.page, &mut self.editor) {
            let overview = &mut editor.group.overview;
            overview.get_or_insert_with(|| Overview::new(page, window, cx));
        }
        self.type_the_version(window, cx);
    }

    fn type_the_version(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = &self.model.page else {
            return;
        };
        let before = version_of(page).to_owned();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(before.clone()));
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(
            &input,
            window,
            |screen, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let typed = input.read(cx).value().trim().to_owned();
                    screen.change_the_version(typed, cx);
                }
                InputEvent::PressEnter { .. } => screen.leave_the_version(window, cx),
                InputEvent::Blur => {
                    screen.close_the_version(cx);
                }
                InputEvent::Focus => {}
            },
        );
        if let Some(overview) = self.overview_tab() {
            overview.typing = Some(Typing {
                input,
                before,
                _events: events,
            });
        }
        cx.notify();
    }

    fn change_the_version(&mut self, version: String, cx: &mut Context<Self>) {
        let page = self.model.page.as_ref();
        if page.is_some_and(|page| version_of(page) != version) {
            self.change(RequestChange::Version(version), cx);
        }
    }

    fn close_the_version(&mut self, cx: &mut Context<Self>) -> Option<Typing> {
        cx.notify();
        self.overview_tab()?.typing.take()
    }

    fn leave_the_version(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_the_version(cx);
        if let Some(overview) = self.overview_tab() {
            overview.change.clone().focus(window, cx);
        }
    }

    fn bring_the_version_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(typing) = self.close_the_version(cx) {
            self.change_the_version(typing.before, cx);
        }
        self.leave_the_version(window, cx);
    }
}
