mod fields;
mod kinds;
mod oauth;

use std::collections::HashMap;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, SharedString, Window, div, px};
use pirap_application::session::AuthAbove;
use pirap_components::{Check, Choice, CodeLanguage, Dropdown, Mark, Press, code, rich, words};
use pirap_domain::request::{AuthKind, Request};
use pirap_domain::template::is_only_a_placeholder;
use pirap_domain::{AuthData, DocKind, SecretSlot};
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use self::fields::{Choosing, Entry, Field, block_of, text_of, with_entry, write};
use super::{Followed, Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::group::{GroupKind, hint};
use crate::screens::request::inputs::{CodeBox, TextBox};
use crate::screens::request::model::{Page, RequestChange};

const LABEL_WIDTH: f32 = 132.;

#[derive(Default)]
pub(super) struct Auth {
    shown: Option<AuthKind>,
    lines: HashMap<&'static str, TextBox>,
    blocks: HashMap<&'static str, CodeBox>,
    left_behind: HashMap<AuthKind, AuthData>,
    left_unknown: Option<AuthData>,
    is_advanced_open: bool,
    followed: Followed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Login {
    Inherited,
    Of(AuthKind),
    Unknown,
}

fn login_of(page: &Page) -> Login {
    match &page.request.auth {
        None if has_nothing_above(page) => Login::Of(AuthKind::None),
        None => Login::Inherited,
        Some(data) => AuthKind::of(data).map_or(Login::Unknown, Login::Of),
    }
}

fn kind_of(page: &Page) -> Option<AuthKind> {
    let data = page.request.auth.as_ref()?;
    AuthKind::of(data).ok()
}

fn has_nothing_above(page: &Page) -> bool {
    GroupKind::of(&page.item.path) == Some(GroupKind::Collection)
}

fn fresh(kind: AuthKind) -> AuthData {
    let named = (AuthKind::FIELD.to_owned(), kind.key().into());
    let starting = oauth::starting_fields(kind);
    let starting = starting.map(|(key, value)| (key.to_owned(), value.into()));
    AuthData([named].into_iter().chain(starting).collect())
}

impl Tab for Auth {
    fn mark(page: &Page) -> Mark {
        let kind = page.request.auth.as_ref().map(AuthKind::of);
        dot_when(kind.is_some_and(|kind| kind != Ok(AuthKind::None)))
    }

    fn new(page: &Page, _: &mut Window, _: &mut Context<RequestScreen>) -> Self {
        Self {
            shown: kind_of(page),
            ..Self::default()
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.keep_to_the_kind_of(page);
        for one in self.lines.values_mut() {
            one.follow(page, window, cx);
        }
        for one in self.blocks.values_mut() {
            one.follow(page, window, cx);
        }
    }

    fn revert(&mut self) {
        for one in self.lines.values_mut() {
            one.revert();
        }
    }

    fn draw(
        &mut self,
        mut shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        self.keep_to_the_kind_of(shown.page);
        let body = match &shown.page.request.auth {
            None if has_nothing_above(shown.page) => vec![sentence(Msg::GroupAuthNone, cx)],
            None => {
                let token = oauth::token_row(shown.page, cx);
                let inherited = inherited(shown.page, cx).when_some(token, |body, token| {
                    body.child(div().mt(px(12.)).child(token))
                });
                vec![inherited]
            }
            Some(data) => match AuthKind::of(data) {
                Ok(AuthKind::None) if shown.page.group.is_some() => {
                    vec![sentence(Msg::GroupAuthNone, cx)]
                }
                Ok(AuthKind::None) => vec![sentence(Msg::AuthNoneSent, cx)],
                Ok(kind) => self.form(kind, &mut shown, window, cx),
                Err(_) => {
                    let kind = data.text(AuthKind::FIELD).unwrap_or_default();
                    vec![sentence(Msg::AuthUnknown { kind }, cx)]
                }
            },
        };
        let users = users_of_this_login(shown.page);
        let users = users.map(|message| hint(&message, cx).into_any_element());
        let choice = kind_choice(shown.page, self.left_unknown.as_ref(), cx);
        let rows = [choice].into_iter().chain(body);
        let rows = rows.map(IntoElement::into_any_element).chain(users);
        self.followed
            .around_as("auth", rows.collect(), window, cx)
            .into_any_element()
    }
}

fn users_of_this_login(page: &Page) -> Option<Msg> {
    let group = page.group.as_ref()?;
    let kind = AuthKind::of(page.request.auth.as_ref()?).ok()?;
    let counts = &group.around.counts;
    (kind != AuthKind::None).then(|| Msg::GroupAuthUsers {
        name: page.item.name.clone(),
        count: digits(counts.requests_with_its_auth as u64),
        all: digits(counts.requests as u64),
    })
}

fn sentence(message: Msg, cx: &App) -> Div {
    let words = rich(&message, cx).text_color(tokens(cx).muted);
    div().px(px(16.)).py(px(12.)).child(words)
}

fn above_kind(above: &AuthAbove, cx: &App) -> String {
    match AuthKind::of(&above.auth) {
        Ok(kind) => kinds::title(kind).to_owned(),
        Err(_) => Msg::AuthUnknownKind.text(cx).to_string(),
    }
}

fn inherit_choice(page: &Page, cx: &App) -> Choice<Login> {
    let Some(above) = &page.around.auth_above else {
        return Choice::new(
            Login::Inherited,
            Msg::AuthInherit.text(cx),
            match page.group {
                Some(_) => Msg::GroupAuthInheritAbout.text(cx),
                None => Msg::AuthInheritAbout.text(cx),
            },
        );
    };
    let name = above.title.clone();
    let kind = above_kind(above, cx);
    let about = if above.path.kind() == DocKind::Folder {
        Msg::AuthInheritFolder { kind }
    } else {
        Msg::AuthInheritCollection { kind }
    };
    let title = Msg::AuthInheritFrom { name };
    Choice::new(Login::Inherited, title.text(cx), about.text(cx))
}

fn given_variable(above: &AuthAbove) -> Option<String> {
    let kind = AuthKind::of(&above.auth).ok()?;
    let mut values = kind.secret_fields().iter();
    values.find_map(|field| {
        let text = above.auth.text(field)?;
        is_only_a_placeholder(&text).then_some(text)
    })
}

fn inherited(page: &Page, cx: &App) -> Div {
    let Some(above) = &page.around.auth_above else {
        let nothing = match page.group {
            Some(_) => Msg::GroupAuthInheritNothing,
            None => Msg::AuthInheritNothing,
        };
        return sentence(nothing, cx);
    };
    let name = above.title.clone();
    let kind = above_kind(above, cx);
    if page.group.is_some() {
        return sentence(Msg::GroupAuthInherited { kind, name }, cx);
    }
    let Some(value) = given_variable(above) else {
        return sentence(Msg::AuthGives { name, kind }, cx);
    };
    sentence(Msg::AuthGivesValue { name, kind }, cx)
        .flex()
        .flex_wrap()
        .gap(px(6.))
        .child(code(value))
}

fn unknown_choice(data: &AuthData, cx: &App) -> Choice<Login> {
    let kind = data.text(AuthKind::FIELD).unwrap_or_default();
    Choice::new(Login::Unknown, kind, Msg::AuthUnknownKind.text(cx))
}

fn kind_choice(
    page: &Page,
    left_unknown: Option<&AuthData>,
    cx: &mut Context<RequestScreen>,
) -> Div {
    let selected = login_of(page);
    let choices = AuthKind::ALL.iter().map(|kind| {
        Choice::new(
            Login::Of(*kind),
            kinds::title(*kind),
            kinds::about(*kind).text(cx),
        )
    });
    let inherit = (!has_nothing_above(page)).then(|| inherit_choice(page, cx));
    let current = page.request.auth.as_ref();
    let unknown = current.filter(|_| selected == Login::Unknown);
    let unknown = unknown
        .or(left_unknown)
        .map(|data| unknown_choice(data, cx));
    let choices = inherit.into_iter().chain(choices).chain(unknown);
    let screen = cx.entity();
    let dropdown = Dropdown::new(
        "auth-kind",
        Msg::AuthKind.text(cx),
        choices.collect(),
        Some(&selected),
        move |picked: &Login, window, cx| {
            screen.update(cx, |screen, cx| screen.choose_auth(*picked, window, cx));
        },
    );
    let dropdown = div().w(px(320.)).child(dropdown);
    if page.group.is_some() {
        let label = Msg::AuthKind.text(cx);
        return div().flex_none().px(px(16.)).pt(px(12.)).child(row(
            label,
            dropdown.into_any_element(),
            cx,
        ));
    }
    div()
        .flex_none()
        .px(px(16.))
        .py(px(8.))
        .border_b_1()
        .border_color(tokens(cx).line)
        .child(dropdown)
}

fn row(label: SharedString, control: AnyElement, cx: &App) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(12.))
        .child(
            words(label)
                .w(px(LABEL_WIDTH))
                .flex_none()
                .pt(px(7.))
                .text_color(tokens(cx).muted),
        )
        .child(div().flex_1().min_w_0().flex().child(control))
}

fn boxed(editor: impl IntoElement, cx: &App) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .border_1()
        .border_color(tokens(cx).line)
        .rounded(px(8.))
        .overflow_hidden()
        .child(editor)
}

fn under_the_controls(content: impl IntoElement) -> Div {
    div().flex().pl(px(LABEL_WIDTH + 12.)).child(content)
}

impl Auth {
    fn keep_to_the_kind_of(&mut self, page: &Page) {
        let kind = kind_of(page);
        if kind != self.shown {
            self.shown = kind;
            self.lines.clear();
            self.blocks.clear();
        }
    }

    fn form(
        &mut self,
        kind: AuthKind,
        shown: &mut Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Vec<Div> {
        let form = oauth::of(kind, &shown.page.request, cx)
            .unwrap_or_else(|| kinds::of(kind, &shown.page.request, cx));
        let last_secret = form
            .main
            .iter()
            .rposition(|field| matches!(field, Field::Secret { .. }));
        let mut rows = Vec::new();
        for (place, field) in form.main.into_iter().enumerate() {
            rows.push(self.field(field, shown, window, cx));
            if last_secret == Some(place) {
                let hint = rich(&Msg::AuthSecretsAt, cx)
                    .text_size(px(12.))
                    .text_color(tokens(cx).muted);
                rows.push(under_the_controls(hint).into_any_element());
            }
        }
        if let Some(token) = oauth::token_row(shown.page, cx) {
            rows.push(under_the_controls(token).into_any_element());
        }
        if !form.advanced.is_empty() {
            rows.push(self.advanced_head(cx));
            if self.is_advanced_open {
                let about = words(Msg::AuthAdvancedAbout.text(cx)).text_color(tokens(cx).muted);
                rows.push(about.into_any_element());
                for field in form.advanced {
                    rows.push(self.field(field, shown, window, cx));
                }
            }
        }
        let last = rows.len().saturating_sub(1);
        let rows = rows.into_iter().enumerate();
        rows.map(|(place, row)| {
            div()
                .px(px(16.))
                .pt(px(if place == 0 { 16. } else { 12. }))
                .when(place == last, |row| row.pb(px(16.)))
                .child(row)
        })
        .collect()
    }

    fn advanced_head(&self, cx: &mut Context<RequestScreen>) -> AnyElement {
        let is_open = self.is_advanced_open;
        let label = Msg::AuthAdvanced.text(cx);
        let icon = if is_open {
            Icon::Chevron
        } else {
            Icon::ChevronRight
        };
        let head = Press::new("auth-advanced", label.clone())
            .radius(6.)
            .min_h(px(28.))
            .gap(px(6.))
            .aria_expanded(is_open)
            .on_click(cx.listener(|screen, _, _, cx| screen.turn_advanced_auth(cx)))
            .child(icon.sized(16.).text_color(tokens(cx).muted))
            .child(words(label));
        div()
            .flex()
            .border_t_1()
            .border_color(tokens(cx).line)
            .pt(px(8.))
            .child(div().ml(px(-6.)).child(head))
            .into_any_element()
    }

    fn field(
        &mut self,
        field: Field,
        shown: &mut Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        match field {
            Field::Line {
                key,
                label,
                usual,
                typed,
            } => {
                let (filled, hinted) = typed.filled_and_hinted(usual);
                let one = self.lines.entry(key).or_insert_with(|| {
                    TextBox::checked(
                        format!("auth-{key}"),
                        move |text| text.is_empty() || typed.allows(text),
                        move |request| text_of(request, key, filled),
                        move |text, request| {
                            if typed.allows(text) {
                                let entry = Entry::unless_usual(text, filled);
                                Some(with_entry(request, key, entry))
                            } else {
                                text.is_empty()
                                    .then(|| with_entry(request, key, Entry::Left))
                            }
                        },
                        shown.page,
                        window,
                        cx,
                    )
                });
                let control = one
                    .field(label.clone(), shown.names)
                    .wrong(one.is_wrong(shown.page, cx))
                    .when_some(
                        oauth::placeholder(key, cx).or_else(|| hinted.map(Into::into)),
                        |field, hint| field.hint(hint),
                    );
                let control = div().flex_1().min_w_0().child(control).into_any_element();
                row(label, control, cx).into_any_element()
            }
            Field::Block { key, label, usual } => {
                let one = self.blocks.entry(key).or_insert_with(|| {
                    CodeBox::of_variables(
                        format!("auth-{key}"),
                        CodeLanguage::Json,
                        move |request: &Request| block_of(request, key, usual),
                        move |text, request| {
                            with_entry(request, key, Entry::unless_usual(&text, usual))
                        },
                        shown.page,
                        window,
                        cx,
                    )
                });
                let editor = one.editor(label.clone(), shown.names);
                let control = boxed(editor, cx).h(px(110.)).into_any_element();
                row(label, control, cx).into_any_element()
            }
            Field::Lines { key, label, about } => {
                let one = self.blocks.entry(key).or_insert_with(|| {
                    CodeBox::of_variables(
                        format!("auth-{key}"),
                        CodeLanguage::Plain,
                        move |request: &Request| block_of(request, key, ""),
                        move |text, request| {
                            with_entry(request, key, Entry::unless_usual(&text, ""))
                        },
                        shown.page,
                        window,
                        cx,
                    )
                });
                let editor = one.editor(label.clone(), shown.names);
                let about = words(about.text(cx))
                    .text_size(px(12.))
                    .text_color(tokens(cx).muted);
                let control = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(boxed(editor, cx).h(px(72.)))
                    .child(about)
                    .into_any_element();
                row(label, control, cx).into_any_element()
            }
            Field::Secret { key, label } => {
                let slot = SecretSlot::auth_field(key);
                let control =
                    shown
                        .secrets
                        .field(&label, &slot, shown.page, shown.names, window, cx);
                row(label, control, cx).into_any_element()
            }
            Field::Switch { key, label, usual } => {
                let usual_text = if usual { "true" } else { "false" };
                let is_on = text_of(&shown.page.request, key, usual_text) == "true";
                let label = label.text(cx);
                let screen = cx.entity();
                let check = Check::new(
                    SharedString::from(format!("auth-{key}")),
                    label.clone(),
                    is_on,
                    move |is_on, _, cx| {
                        let entry = if is_on == usual {
                            Entry::Left
                        } else {
                            Entry::On(is_on)
                        };
                        screen.update(cx, |screen, cx| write(screen, key, entry, cx));
                    },
                )
                .text(label);
                under_the_controls(check).into_any_element()
            }
            Field::Pick {
                key,
                label,
                usual,
                choices,
            } => {
                let written = text_of(&shown.page.request, key, usual);
                let selected = choices
                    .iter()
                    .map(|choice| choice.value)
                    .find(|value| *value == written);
                dropdown(key, label, choices, selected, cx, move |picked| {
                    Entry::unless_usual(picked, usual)
                })
            }
            Field::Either {
                key,
                label,
                off,
                on,
            } => {
                let is_on = text_of(&shown.page.request, key, "false") == "true";
                let (off_value, on_value) = (off.value, on.value);
                let selected = if is_on { on_value } else { off_value };
                dropdown(
                    key,
                    label,
                    vec![off, on],
                    Some(selected),
                    cx,
                    move |picked| {
                        if picked == on_value {
                            Entry::On(true)
                        } else {
                            Entry::Left
                        }
                    },
                )
            }
        }
    }
}

fn dropdown(
    key: &'static str,
    label: SharedString,
    choices: Vec<Choosing>,
    selected: Option<&'static str>,
    cx: &mut Context<RequestScreen>,
    entry_of: impl Fn(&'static str) -> Entry + 'static,
) -> AnyElement {
    let choices = choices
        .into_iter()
        .map(|choice| Choice::new(choice.value, choice.title, choice.about.text(cx)));
    let screen = cx.entity();
    let dropdown = Dropdown::new(
        SharedString::from(format!("auth-{key}")),
        label.clone(),
        choices.collect(),
        selected.as_ref(),
        move |picked: &&'static str, _, cx| {
            let entry = entry_of(picked);
            screen.update(cx, |screen, cx| write(screen, key, entry, cx));
        },
    );
    let control = div().w(px(260.)).child(dropdown).into_any_element();
    row(label, control, cx).into_any_element()
}

impl RequestScreen {
    fn auth_tab(&mut self) -> Option<&mut Auth> {
        self.editor.as_mut()?.sections.auth.as_mut()
    }

    fn turn_advanced_auth(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.auth_tab() {
            tab.is_advanced_open = !tab.is_advanced_open;
            cx.notify();
        }
    }

    fn choose_auth(&mut self, picked: Login, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.model.page.clone() else {
            return;
        };
        let current = login_of(&page);
        if picked == current {
            return;
        }
        let Some(tab) = self.auth_tab() else {
            return;
        };
        if let Some(data) = page.request.auth.clone() {
            match current {
                Login::Of(kind) => {
                    tab.left_behind.insert(kind, data);
                }
                Login::Unknown => tab.left_unknown = Some(data),
                Login::Inherited => {}
            }
        }
        let next = match picked {
            Login::Inherited => None,
            Login::Of(AuthKind::None) if has_nothing_above(&page) => None,
            Login::Of(kind) => {
                let kept = tab.left_behind.get(&kind).cloned();
                Some(kept.unwrap_or_else(|| fresh(kind)))
            }
            Login::Unknown => tab.left_unknown.clone(),
        };
        if let Some(editor) = &mut self.editor {
            editor.secrets.close_all(&page, window, cx);
        }
        self.change(RequestChange::Auth(next), cx);
    }
}
