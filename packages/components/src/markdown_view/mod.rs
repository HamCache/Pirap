mod picture;

use std::sync::Arc;

use gpui_kit::base::text::{Link, MarkdownExtensions, TextView, TextViewStyle};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, FontWeight, ImageCacheError, ImageSource, Role, SharedString, StyleRefinement, Window,
    div, px, rems,
};
use pirap_text::without_word_ends;
use pirap_themes::{CODE_FAMILY, Tokens, faded, tokens};

use crate::Named as _;
use picture::{OnLink, PictureBlock, PictureInALine, is_a_web_address};

const TEXT: f32 = 14.;
const LEADING: f32 = 1.6;

#[derive(IntoElement)]
pub struct MarkdownView {
    id: SharedString,
    label: SharedString,
    text: SharedString,
    on_link: OnLink,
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
            on_link: Arc::new(on_link),
        }
    }
}

impl RenderOnce for MarkdownView {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let on_link = self.on_link.clone();
        let extensions = MarkdownExtensions::default()
            .raw_html(false)
            .plugin(PictureBlock(self.on_link.clone()))
            .plugin(PictureInALine(self.on_link));
        let text = TextView::markdown(SharedString::from(format!("{}-text", self.id)), self.text)
            .style(style(tokens))
            .markdown_extensions(extensions)
            .image_source(|_| no_picture())
            .link(|link, _| web_link(link))
            .on_link_click(move |url, _, window, cx| on_link(url, window, cx))
            .selectable(true);
        div()
            .id(self.id)
            .role(Role::Document)
            .named(without_word_ends(&self.label))
            .w_full()
            .min_w_0()
            .text_size(px(TEXT))
            .line_height(gpui_kit::relative(LEADING))
            .text_color(tokens.ink)
            .child(text)
    }
}
