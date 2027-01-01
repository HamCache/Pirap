mod shape;
mod strip;
pub(in crate::screens::request) mod svg;
mod toolbar;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Entity, Image, ImageFormat, ObjectFit, Role,
    SharedString, Window, div, img, px,
};
use pirap_components::{
    Button, CodeEditor, CodeLanguage, CodeText, Mark, MarkdownView, Named as _, words,
};
use pirap_domain::DocPath;
use pirap_text::{Msg, size};
use pirap_themes::tokens;

use super::{Part, centred, title};
use crate::screens::environment::model::WriteFailure;
use crate::screens::request::RequestScreen;
use crate::screens::request::model::RequestCommand;
use crate::screens::request::outcome::{Got, Reply};
use shape::{FORMATTED_APART, LARGE, Shape};
use svg::{DrawSvg, DrawnSvg};

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Pretty,
    Raw,
    Preview,
}

enum Pretty {
    NotAsked,
    Making,
    Made(SharedString),
    NotPossible,
}

enum Picture {
    AsItCame(Arc<Image>),
    NotDrawn,
    Drawing,
    Drawn {
        image: Arc<Image>,
        width: f32,
        height: f32,
    },
    NotPossible,
}

impl Picture {
    fn open(format: ImageFormat, body: &[u8]) -> Self {
        if format == ImageFormat::Svg {
            return Self::NotDrawn;
        }
        if !svg::is_small_enough_to_decode(body) {
            return Self::NotPossible;
        }
        Self::AsItCame(Arc::new(Image::from_bytes(format, body.to_vec())))
    }

    fn of_an_svg(drawn: Option<DrawnSvg>) -> Self {
        let drawn = drawn.filter(|drawn| svg::is_small_enough_to_decode(&drawn.png));
        drawn.map_or(Self::NotPossible, |drawn| Self::Drawn {
            image: Arc::new(Image::from_bytes(ImageFormat::Png, drawn.png)),
            width: drawn.width,
            height: drawn.height,
        })
    }
}

pub(super) enum Note {
    Copied,
    Saved(PathBuf),
    NotSaved(PathBuf, WriteFailure),
}

#[cfg(any(feature = "dev", debug_assertions))]
struct PreviewNext;

#[cfg(any(feature = "dev", debug_assertions))]
impl gpui_kit::Global for PreviewNext {}

#[cfg(any(feature = "dev", debug_assertions))]
impl RequestScreen {
    pub(crate) fn preview_the_next_answer(cx: &mut App) {
        cx.set_global(PreviewNext);
    }
}

fn is_previewed_first(cx: &mut App) -> bool {
    #[cfg(any(feature = "dev", debug_assertions))]
    if cx.has_global::<PreviewNext>() {
        cx.remove_global::<PreviewNext>();
        return true;
    }
    let _ = cx;
    false
}

pub(in crate::screens) trait HoldsBody: Sized + 'static {
    const SAVES: bool;

    fn draws_svg(&self) -> Option<DrawSvg>;

    fn with_body(
        &mut self,
        got: &Got,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Body, &mut Context<Self>),
    );

    fn save_body(&mut self, got: &Got, window: &mut Window, cx: &mut Context<Self>);
}

pub(in crate::screens) struct Body {
    pub(super) own: Option<DocPath>,
    shape: Shape,
    is_text: bool,
    view: View,
    language: CodeLanguage,
    raw: SharedString,
    unread: Option<&'static str>,
    is_by_line: bool,
    pretty: Pretty,
    code: Entity<CodeText>,
    shown: Option<(View, CodeLanguage)>,
    picture: Option<Picture>,
    note: Option<Note>,
}

impl Part for Body {
    fn mark(_: &Got) -> Mark {
        Mark::Nothing
    }

    fn new(got: &Got, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self::open(got, window, cx)
    }

    fn draw(
        &mut self,
        got: &Got,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.show(got, window, cx))
            .children(strip::strip(got, self.own.as_ref(), cx))
            .into_any_element()
    }
}

impl Body {
    pub fn open<H: HoldsBody>(got: &Got, window: &mut Window, cx: &mut Context<H>) -> Self {
        let answer = &got.answer;
        let shape = shape::shape(&answer.headers, &answer.body);
        let of_its_text = shape::language_of_its_text(shape, answer.body.len());
        let language = of_its_text.unwrap_or(CodeLanguage::Plain);
        let (raw, unread) = match of_its_text {
            Some(_) => shape::decoded(&answer.headers, &answer.body),
            None => (String::new(), None),
        };
        let picture = match shape {
            Shape::Picture(format) => Some(Picture::open(format, &answer.body)),
            _ => None,
        };
        let code = cx.new(|cx| CodeText::without_variables(language, "", window, cx));
        Self {
            view: if is_previewed_first(cx) || picture.is_some() {
                View::Preview
            } else {
                View::Pretty
            },
            shape,
            is_text: of_its_text.is_some(),
            language,
            raw: raw.into(),
            unread,
            is_by_line: shape::is_by_line(&answer.headers),
            pretty: Pretty::NotAsked,
            code,
            shown: None,
            picture,
            note: None,
            own: None,
        }
    }

    pub fn show<H: HoldsBody>(
        &mut self,
        got: &Got,
        window: &mut Window,
        cx: &mut Context<H>,
    ) -> AnyElement {
        self.fill(got, window, cx);
        self.draw_the_svg(got, window, cx);
        let toolbar = (self.shape != Shape::Empty).then(|| self.toolbar(got, cx));
        let content = self.content(got, cx);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(toolbar)
            .child(content)
            .children(self.note(cx))
            .into_any_element()
    }

    fn format<H: HoldsBody>(&mut self, got: &Got, window: &mut Window, cx: &mut Context<H>) {
        let (text, language) = (self.raw.clone(), self.language);
        let is_by_line = self.is_by_line;
        let made = |pretty: Option<String>| match pretty {
            Some(text) => Pretty::Made(text.into()),
            None => Pretty::NotPossible,
        };
        if text.len() <= FORMATTED_APART {
            self.pretty = made(shape::pretty(&text, language, is_by_line));
            return;
        }
        self.pretty = Pretty::Making;
        let formatting = cx
            .background_executor()
            .spawn(async move { shape::pretty(&text, language, is_by_line) });
        let got = got.clone();
        cx.spawn_in(window, async move |screen, cx| {
            let pretty = formatting.await;
            let _ = screen.update(cx, |screen, cx| {
                screen.with_body(&got, cx, |body, _| {
                    if body.language == language {
                        body.pretty = made(pretty);
                    }
                });
            });
        })
        .detach();
    }

    fn draw_the_svg<H: HoldsBody>(&mut self, got: &Got, window: &mut Window, cx: &mut Context<H>) {
        if self.view != View::Preview || !matches!(self.picture, Some(Picture::NotDrawn)) {
            return;
        }
        self.picture = Some(Picture::Drawing);
        let svg = got.answer.body.to_vec();
        let got = got.clone();
        cx.spawn_in(window, async move |screen, cx| {
            let Ok(draw) = screen.update(cx, |screen, _| screen.draws_svg()) else {
                return;
            };
            let drawing = cx
                .background_executor()
                .spawn(async move { draw.and_then(|draw| draw(svg)) });
            let drawn = drawing.await;
            let _ = screen.update(cx, |screen, cx| {
                screen.with_body(&got, cx, |body, _| {
                    body.picture = Some(Picture::of_an_svg(drawn));
                });
            });
        })
        .detach();
    }

    fn fill<H: HoldsBody>(&mut self, got: &Got, window: &mut Window, cx: &mut Context<H>) {
        if !self.is_text || self.view == View::Preview {
            return;
        }
        if self.view == View::Pretty && matches!(self.pretty, Pretty::NotAsked) {
            self.format(got, window, cx);
        }
        let wanted = (self.view, self.language);
        if self.shown == Some(wanted) {
            return;
        }
        let text = match (self.view, &self.pretty) {
            (View::Pretty, Pretty::Made(text)) => text.clone(),
            (View::Pretty, Pretty::Making) => return,
            _ => self.raw.clone(),
        };
        self.shown = Some(wanted);
        let language = self.language;
        self.code.update(cx, |code, cx| {
            code.set_language(language, cx);
            code.set_text(text, window, cx);
        });
    }

    #[cfg(feature = "perf")]
    pub fn has_drawn_its_lines(&self, cx: &App) -> bool {
        let is_filled = self.shown.is_some_and(|(view, _)| view == View::Pretty);
        let rows = self.code.read(cx).editor().read(cx).visible_row_range();
        is_filled && rows.is_some_and(|rows| rows.len() > 1)
    }

    fn is_formatting(&self) -> bool {
        self.view == View::Pretty && matches!(self.pretty, Pretty::Making)
    }

    fn save_button<H: HoldsBody>(got: &Got, cx: &mut Context<H>) -> Option<Button> {
        let got = got.clone();
        let screen = cx.entity();
        H::SAVES.then(|| {
            Button::new("answer-save-body", Msg::AnswerSave.text(cx)).on_click(
                move |_, window, cx| {
                    screen.update(cx, |screen, cx| screen.save_body(&got, window, cx));
                },
            )
        })
    }

    fn cannot_show<H: HoldsBody>(
        got: &Got,
        heading: Msg,
        about: Msg,
        cx: &mut Context<H>,
    ) -> AnyElement {
        let button = Self::save_button(got, cx);
        centred(cx)
            .child(title(heading.text(cx), cx))
            .child(words(about.text(cx)))
            .children(button)
            .into_any_element()
    }

    fn picture(picture: &Picture, cx: &App) -> AnyElement {
        let image = match picture {
            Picture::AsItCame(image) => img(image.clone()).object_fit(ObjectFit::ScaleDown),
            Picture::Drawn {
                image,
                width,
                height,
            } => img(image.clone())
                .w(px(*width))
                .h(px(*height))
                .object_fit(ObjectFit::Contain),
            Picture::NotDrawn | Picture::Drawing => {
                return centred(cx)
                    .id("answer-drawing")
                    .test_support()
                    .child(words(Msg::AnswerDrawing.text(cx)))
                    .into_any_element();
            }
            Picture::NotPossible => {
                return centred(cx)
                    .child(title(Msg::AnswerNotDrawn.text(cx), cx))
                    .child(words(Msg::AnswerNotDrawnAbout.text(cx)))
                    .into_any_element();
            }
        };
        div()
            .id("answer-picture")
            .test_support()
            .role(Role::Image)
            .named(Msg::AnswerPreview.text(cx))
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(16.))
            .child(image.max_w_full().max_h_full())
            .into_any_element()
    }

    fn preview(&self, cx: &App) -> AnyElement {
        if let Some(picture) = &self.picture {
            return Self::picture(picture, cx);
        }
        if self.language == CodeLanguage::Markdown && self.raw.len() <= LARGE {
            return div()
                .flex_1()
                .min_h_0()
                .child(
                    MarkdownView::new(
                        "answer-preview",
                        Msg::AnswerPreview.text(cx),
                        self.raw.clone(),
                        |_, _, _| {},
                    )
                    .scrolls(),
                )
                .into_any_element();
        }
        centred(cx)
            .child(title(Msg::AnswerNoPreview.text(cx), cx))
            .child(words(Msg::AnswerNoPreviewAbout.text(cx)))
            .into_any_element()
    }

    fn content<H: HoldsBody>(&self, got: &Got, cx: &mut Context<H>) -> AnyElement {
        let length = size(got.answer.body.len() as u64);
        match self.shape {
            Shape::Empty => centred(cx)
                .child(title(Msg::RequestNoBody.text(cx), cx))
                .child(words(Msg::AnswerEmptyAbout.text(cx)))
                .into_any_element(),
            Shape::TooLarge => Self::cannot_show(
                got,
                Msg::AnswerTooLarge,
                Msg::AnswerTooLargeAbout { size: length },
                cx,
            ),
            Shape::Picture(_) if self.view == View::Preview => self.preview(cx),
            Shape::Picture(_) | Shape::Binary if !self.is_text => {
                let kind = shape::media_type(&got.answer.headers);
                let about = if kind.is_empty() {
                    Msg::AnswerBinaryUnknown { size: length }
                } else {
                    Msg::AnswerBinaryAbout { kind, size: length }
                };
                Self::cannot_show(got, Msg::AnswerBinary, about, cx)
            }
            Shape::Text(_) if self.view == View::Preview => self.preview(cx),
            Shape::Text(_) | Shape::Picture(_) | Shape::Binary if self.is_formatting() => {
                let formatting = Msg::AnswerFormatting { size: length };
                centred(cx)
                    .id("answer-formatting")
                    .child(words(formatting.text(cx)))
                    .into_any_element()
            }
            Shape::Text(_) | Shape::Picture(_) | Shape::Binary => {
                let label = Msg::RequestAnswerBody.text(cx);
                div()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(tokens(cx).line)
                    .child(CodeEditor::new("answer-body", label, &self.code).read_only(true))
                    .into_any_element()
            }
        }
    }

    fn copy<H: HoldsBody>(&mut self, cx: &mut Context<H>) {
        let text = self.code.read(cx).text(cx);
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        self.note = Some(Note::Copied);
    }
}

impl HoldsBody for RequestScreen {
    const SAVES: bool = true;

    fn draws_svg(&self) -> Option<DrawSvg> {
        self.draw_svg.clone()
    }

    fn with_body(
        &mut self,
        got: &Got,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Body, &mut Context<Self>),
    ) {
        let mut parts = self.answer_parts.values_mut();
        let Some(body) = parts
            .find(|parts| parts.got == *got)
            .and_then(|parts| parts.body.as_mut())
        else {
            return;
        };
        change(body, cx);
        cx.notify();
    }

    fn save_body(&mut self, got: &Got, window: &mut Window, cx: &mut Context<Self>) {
        let shape = shape::shape(&got.answer.headers, &got.answer.body);
        let name = shape::file_name(&got.answer.headers, shape);
        self.choose_where_to_save(got.clone(), &name, window, cx);
    }
}

impl RequestScreen {
    pub(in crate::screens::request) fn answer_was_saved(
        &mut self,
        got: &Got,
        file: PathBuf,
        problem: Option<WriteFailure>,
        cx: &mut Context<Self>,
    ) {
        let is_shown = self
            .model
            .page
            .as_ref()
            .is_some_and(|page| matches!(&page.reply, Reply::Answered(shown) if shown == got));
        if problem.is_some() && !is_shown {
            self.send(RequestCommand::SayAnswerNotSaved(file.clone()), cx);
        }
        self.with_body(got, cx, |body, _| {
            body.note = Some(match problem {
                Some(problem) => Note::NotSaved(file, problem),
                None => Note::Saved(file),
            });
        });
    }
}
