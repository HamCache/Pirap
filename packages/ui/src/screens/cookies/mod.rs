pub(crate) mod desk;
mod editor;
mod form;
mod lines;
mod list;
pub mod model;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod states;

use std::collections::HashSet;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, FocusHandle, FontWeight, Subscription, Window, div, px,
};
use pirap_application::session::{CookieFormError, CookiePlace, CookieScope};
use pirap_components::{IconButton, ModalFocus, ModalFrame, ModalKind, tip, words};
use pirap_domain::Cookie;
use pirap_icons::Icon;
use pirap_text::{Language, Msg, language};
use pirap_themes::tokens;

use crate::screens::cookies::editor::{Editor, Part, Start, Trouble};
use crate::screens::cookies::lines::Lines;
use crate::screens::cookies::model::{CookieModel, CookieView, FormId};
use crate::shared::{Command, Outbox};
use crate::shell::footer_button;

const WIDTH: f32 = 860.;

pub struct CookiePanel {
    pub model: CookieModel,
    outbox: Outbox,
    focus: Option<ModalFocus>,
    trigger: FocusHandle,
    search: Entity<InputState>,
    revealed: HashSet<CookiePlace>,
    editor: Option<Editor>,
    last_form: FormId,
    lines: Lines,
    placeholder_in: Option<&'static Language>,
    _typing: Subscription,
}

impl CookiePanel {
    pub fn new(outbox: Outbox, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        let typing = cx.subscribe(&search, |panel: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                panel.show_the_lines(cx);
                panel.lines.go_to_the_top();
            }
        });
        Self {
            model: CookieModel::default(),
            outbox,
            focus: None,
            trigger: cx.focus_handle(),
            search,
            revealed: HashSet::new(),
            editor: None,
            last_form: FormId::default(),
            lines: Lines::new(),
            placeholder_in: None,
            _typing: typing,
        }
    }

    pub fn set(&mut self, model: CookieModel, cx: &mut Context<Self>) {
        self.model = model;
        self.show_the_lines(cx);
    }

    fn show_the_lines(&mut self, cx: &mut Context<Self>) {
        let groups = match &self.model.view {
            CookieView::Ready(list) => list.matching(&self.search.read(cx).value()),
            CookieView::Loading | CookieView::Unreadable(_) => Vec::new(),
        };
        self.lines.show(groups, cx);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.focus.is_some()
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            return;
        }
        self.trigger.focus(window, cx);
        self.focus = Some(ModalFocus::open(window, cx));
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.outbox.send(Command::LoadCookies, cx);
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = self.focus.take() {
            self.forget(cx);
            focus.close(window, cx);
        }
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if self.focus.take().is_some() {
            self.forget(cx);
        }
    }

    pub fn focus_the_window(&self, window: &mut Window, cx: &mut Context<Self>) {
        match (&self.editor, &self.focus) {
            (Some(editor), _) => editor.name.update(cx, |name, cx| name.focus(window, cx)),
            (None, Some(focus)) => focus.safe().focus(window, cx),
            (None, None) => {}
        }
    }

    pub fn add(&mut self, domain: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_form(Start::New { domain }, window, cx);
    }

    pub fn change(&mut self, cookie: &Cookie, window: &mut Window, cx: &mut Context<Self>) {
        self.open_form(Start::Change(cookie), window, cx);
    }

    fn open_form(&mut self, start: Start<'_>, window: &mut Window, cx: &mut Context<Self>) {
        self.last_form = self.last_form.next();
        self.editor = Some(Editor::open(self.last_form, start, window, cx));
        cx.notify();
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_mut().filter(|form| form.saving.is_none()) else {
            return;
        };
        match editor.form(cx) {
            Ok(form) => {
                editor.saving = Some(form.clone());
                let save = Command::SaveCookie {
                    asked_by: editor.id,
                    before: editor.before.clone(),
                    form,
                };
                self.outbox.send(save, cx);
                cx.notify();
            }
            Err(trouble) => self.trouble(trouble, cx),
        }
    }

    pub(crate) fn saved(
        &mut self,
        asked_by: FormId,
        place: CookiePlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.form_that_asked(asked_by) else {
            return;
        };
        let sent = editor.saving.take();
        if editor.form(cx).ok() == sent {
            self.close_form(window, cx);
        } else {
            editor.before = Some(place);
            cx.notify();
        }
    }

    pub(crate) fn refused(
        &mut self,
        asked_by: FormId,
        refusal: CookieFormError,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self.form_that_asked(asked_by) {
            editor.saving = None;
            self.trouble(Trouble::of(refusal), cx);
        }
    }

    fn form_that_asked(&mut self, asked_by: FormId) -> Option<&mut Editor> {
        self.editor.as_mut().filter(|form| form.id == asked_by)
    }

    fn trouble(&mut self, trouble: Trouble, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.editor {
            editor.trouble = Some(trouble);
            cx.notify();
        }
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.editor
            && editor.trouble.take().is_some()
        {
            cx.notify();
        }
    }

    fn close_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = None;
        self.focus_the_window(window, cx);
        cx.notify();
    }

    fn delete(
        &mut self,
        scope: CookieScope,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if click.click_count() > 1 {
            return;
        }
        self.outbox.send(Command::DeleteCookies(scope), cx);
        self.focus_the_window(window, cx);
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.outbox.send(Command::UndoCookieDelete, cx);
        self.focus_the_window(window, cx);
    }

    fn reveal(&mut self, place: CookiePlace, cx: &mut Context<Self>) {
        if !self.revealed.remove(&place) {
            self.revealed.insert(place);
        }
        cx.notify();
    }

    fn forget(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        self.revealed.clear();
        self.set(CookieModel::default(), cx);
        self.outbox.send(Command::ForgetDeletedCookies, cx);
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, is_list) = match &self.editor {
            Some(editor) if editor.before.is_some() => (Msg::CookiesEdit, false),
            Some(_) => (Msg::CookiesAdd, false),
            None => (Msg::CookiesTitle, true),
        };
        let close = is_list.then(|| {
            let label = Msg::CookiesClose.text(cx);
            IconButton::new("cookies-close", Icon::Close, label)
                .on_click(cx.listener(|panel, _, window, cx| panel.close(window, cx)))
        });
        let workspace = is_list.then(|| {
            words(self.model.workspace.clone())
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(tokens(cx).muted)
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .pl(px(20.))
            .pr(px(14.))
            .pt(px(14.))
            .pb(px(10.))
            .child(
                words(title.text(cx))
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD),
            )
            .children(workspace)
            .child(div().flex_1())
            .children(close)
    }

    fn trouble_of(&self, part: Part) -> Option<&Msg> {
        let trouble = self.editor.as_ref()?.trouble.as_ref()?;
        (trouble.part == part).then_some(&trouble.message)
    }
}

impl Render for CookiePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spoken = language(cx);
        if self.placeholder_in != Some(spoken) {
            self.placeholder_in = Some(spoken);
            let placeholder = Msg::CookiesSearch.text(cx);
            self.search.update(cx, |search, cx| {
                search.set_placeholder(placeholder, window, cx);
            });
        }
        self.lines.follow(window, cx);
        self.lines.guess_the_heights();
        let name = Msg::CookiesTitle.text(cx);
        let trigger = footer_button("cookies", name.clone(), cx)
            .flex_none()
            .aria_expanded(self.is_open())
            .focus(&self.trigger)
            .tooltip(tip(name.clone()))
            .on_click(cx.listener(|panel, _, window, cx| panel.open(window, cx)))
            .child(Icon::Cookie.sized(15.).text_color(tokens(cx).ink))
            .child(words(name.clone()));
        let frame = self
            .focus
            .as_ref()
            .map(|focus| ModalFrame::new("cookies-window", name, ModalKind::Form, focus));
        let modal = frame.map(|frame| {
            let body = match &self.editor {
                Some(editor) => self.form(editor, cx).into_any_element(),
                None => self.list(cx),
            };
            frame
                .flex_col()
                .overflow_hidden()
                .w(px(WIDTH))
                .child(self.header(cx))
                .child(body)
        });
        div().flex_none().child(trigger).children(modal)
    }
}
