mod picture;
mod worded;

use std::sync::Arc;

use gpui_kit::base::input::Copy;
use gpui_kit::base::text::{Link, MarkdownExtensions, TextView, TextViewState, TextViewStyle};
use gpui_kit::base::{TestSupportExt as _, TextSelection};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClipboardItem, Entity, FontWeight, ImageCacheError, ImageSource, KeyDownEvent, ListOffset,
    Role, SharedString, StyleRefinement, Window, div, px, rems,
};
use pirap_text::without_word_ends;
use pirap_themes::{CODE_FAMILY, Tokens, faded, tokens};

use crate::{Named as _, focus_ring};
use picture::{OnLink, PictureBlock, PictureInALine, is_a_web_address};
use worded::Worded;

const TEXT: f32 = 14.;
const LEADING: f32 = 1.6;
const ONE_ROW: f32 = TEXT * LEADING;

#[derive(IntoElement)]
pub struct MarkdownView {
    id: SharedString,
    label: SharedString,
    text: SharedString,
    on_link: OnLink,
    scrolls: bool,
}

fn heading(level: u8, tokens: &Tokens) -> StyleRefinement {
    let size = match level {
        1 => 20.,
        2 => 16.,
        _ => TEXT,
    };
    let style = StyleRefinement::default()
        .text_size(px(size))
        .font_weight(FontWeight::BOLD);
    if level == 2 {
        style
            .pb(px(4.))
            .mb(px(8.))
            .border_b_1()
            .border_color(tokens.line)
    } else {
        style
    }
}

fn style(tokens: &'static Tokens) -> TextViewStyle {
    let code = StyleRefinement::default()
        .px(px(12.))
        .py(px(10.))
        .rounded(px(8.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.sunk)
        .font_family(CODE_FAMILY)
        .text_size(px(12.5));
    TextViewStyle::default()
        .with_foreground(tokens.ink.into())
        .with_muted_foreground(tokens.muted.into())
        .with_link(tokens.accent.into())
        .with_selection(faded(tokens.accent, 0.28))
        .with_border(tokens.line.into())
        .with_code_background(tokens.sunk.into())
        .with_paragraph_gap(rems(0.75))
        .with_heading(move |level| heading(level, tokens))
        .with_code_block(code)
        .with_table_head(
            StyleRefinement::default()
                .bg(gpui_kit::transparent_black())
                .text_color(tokens.ink)
                .font_weight(FontWeight::BOLD),
        )
        .with_inline_code_style(
            StyleRefinement::default()
                .font_family(CODE_FAMILY)
                .text_size(px(12.5))
                .bg(tokens.sunk),
        )
}

fn no_picture() -> ImageSource {
    ImageSource::from(|_: &mut Window, _: &mut App| {
        Some(Err(ImageCacheError::Asset("not loaded".into())))
    })
}

fn web_link(link: &Link) -> Option<Link> {
    let url = link.url.as_ref();
    let is_mail = url
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"));
    (is_mail || is_a_web_address(url)).then(|| link.clone())
}

impl MarkdownView {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        text: impl Into<SharedString>,
        on_link: impl Fn(&str, &mut Window, &mut App) + Send + Sync + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            text: text.into(),
            on_link: Arc::new(move |url, window, cx| {
                on_link(&without_word_ends(&url.to_owned().into()), window, cx);
            }),
            scrolls: false,
        }
    }

    pub fn scrolls(mut self) -> Self {
        self.scrolls = true;
        self
    }
}

fn copy_without_word_ends(window: &mut Window, cx: &mut App) {
    let text = TextSelection::selected_text(window, cx);
    let text = text.trim();
    if !text.is_empty() {
        let text = without_word_ends(&text.to_owned().into());
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        cx.stop_propagation();
    }
}

fn scroll(state: &Entity<TextViewState>, event: &KeyDownEvent, cx: &mut App) {
    if event.keystroke.modifiers.modified() {
        return;
    }
    let list = state.read(cx).list_state().clone();
    let row = px(ONE_ROW);
    let page = (list.viewport_bounds().size.height - row).max(row);
    match event.keystroke.key.as_str() {
        "down" => list.scroll_by(row),
        "up" => list.scroll_by(-row),
        "pagedown" => list.scroll_by(page),
        "pageup" => list.scroll_by(-page),
        "home" => list.scroll_to(ListOffset::default()),
        "end" => list.scroll_to_end(),
        _ => return,
    }
    cx.stop_propagation();
    state.update(cx, |_, cx| cx.notify());
}

impl RenderOnce for MarkdownView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let key = |part: &str| SharedString::from(format!("{}-{part}", self.id));
        let worded = window.use_keyed_state(key("words"), cx, |_, _| Worded::default());
        let (text, is_marked) = worded.update(cx, |worded, cx| {
            (worded.show(&self.text, cx), worded.is_marked())
        });
        let state =
            window.use_keyed_state(key("state"), cx, |_, cx| TextViewState::markdown("", cx));
        state.update(cx, |state, cx| state.set_text(&text, cx));
        let on_link = self.on_link.clone();
        let extensions = MarkdownExtensions::default()
            .raw_html(false)
            .plugin(PictureBlock(self.on_link.clone()))
            .plugin(PictureInALine(self.on_link));
        let text = TextView::new(&state)
            .style(style(tokens))
            .markdown_extensions(extensions)
            .image_source(|_| no_picture())
            .link(|link, _| web_link(link))
            .on_link_click(move |url, _, window, cx| on_link(url, window, cx))
            .scrollable(self.scrolls)
            .when(self.scrolls, |text| text.px(px(20.)).pt(px(8.)))
            .selectable(true);
        let focus =
            window.use_keyed_state(key("focus"), cx, |_, cx| cx.focus_handle().tab_stop(true));
        let focus = focus.read(cx).clone();
        div()
            .id(self.id)
            .test_support()
            .role(Role::Document)
            .named(without_word_ends(&self.label))
            .w_full()
            .min_w_0()
            .text_size(px(TEXT))
            .line_height(gpui_kit::relative(LEADING))
            .text_color(tokens.ink)
            .when(is_marked, |view| {
                view.capture_action(|_: &Copy, window, cx| copy_without_word_ends(window, cx))
            })
            .when(self.scrolls, |view| {
                view.relative()
                    .h_full()
                    .track_focus(&focus)
                    .on_key_down(move |event, _, cx| scroll(&state, event, cx))
                    .children(focus_ring(&focus, 0., -2., window, cx))
            })
            .child(text)
    }
}
