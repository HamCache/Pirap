use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Entity, FontWeight, Role, SharedString, div, px};
use pirap_components::{Button, Check, Field, IconButton, Named as _, words};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::CookiePanel;
use super::editor::{Editor, Part};

impl CookiePanel {
    pub(super) fn form(&self, editor: &Editor, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx);
        let eye = IconButton::new(
            "cookie-value-eye",
            Icon::Eye,
            Msg::CookiesShowValue.text(cx),
        )
        .on(editor.is_value_shown)
        .on_click(cx.listener(|panel, _, window, cx| panel.show_the_value(window, cx)));
        let value = labelled(Msg::CookiesValue.text(cx), cx).child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    Field::new(
                        "cookie-value-field",
                        Msg::CookiesValue.text(cx),
                        &editor.value,
                    )
                    .code()
                    .flex_1()
                    .min_w_0(),
                )
                .child(eye),
        );
        let secure = self.check(
            "cookie-secure",
            Msg::CookiesSecure,
            editor.is_secure,
            |editor| editor.is_secure = !editor.is_secure,
            cx,
        );
        let subdomains = self.check(
            "cookie-subdomains",
            Msg::CookiesForSubdomains,
            editor.is_for_subdomains,
            |editor| editor.is_for_subdomains = !editor.is_for_subdomains,
            cx,
        );
        let flags = labelled(Msg::CookiesFlags.text(cx), cx)
            .items_start()
            .child(secure)
            .child(subdomains)
            .children(
                editor
                    .before
                    .is_some()
                    .then(|| hint(Msg::CookiesKeeps.text(cx), cx)),
            );
        let cancel = Button::new("cookie-cancel", Msg::CommonCancel.text(cx))
            .on_click(cx.listener(|panel, _, window, cx| panel.close_form(window, cx)));
        let save = Button::new("cookie-save", Msg::CommonSave.text(cx))
            .primary()
            .working(editor.saving.is_some())
            .on_click(cx.listener(|panel, _, _, cx| panel.save(cx)));
        div()
            .id("cookie-form")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(14.))
            .px(px(20.))
            .pt(px(4.))
            .pb(px(18.))
            .child(pair(
                self.input(
                    Msg::CookiesName,
                    "cookie-name-field",
                    &editor.name,
                    Part::Name,
                    cx,
                ),
                value,
            ))
            .child(pair(
                self.input(
                    Msg::CookiesDomain,
                    "cookie-domain-field",
                    &editor.domain,
                    Part::Domain,
                    cx,
                ),
                self.input(
                    Msg::CookiesPath,
                    "cookie-path-field",
                    &editor.path,
                    Part::Path,
                    cx,
                ),
            ))
            .child(pair(
                self.input(
                    Msg::CookiesExpires,
                    "cookie-expires-field",
                    &editor.expires,
                    Part::Expires,
                    cx,
                )
                .child(hint(Msg::CookiesExpiryHint.text(cx), cx)),
                flags,
            ))
            .children(
                self.trouble_of(Part::Form)
                    .map(|message| alert(message.text(cx), cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .border_color(tokens.line)
                    .child(cancel)
                    .child(div().flex_1())
                    .child(save),
            )
    }

    fn input(
        &self,
        label: Msg,
        id: &'static str,
        state: &Entity<InputState>,
        part: Part,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = label.text(cx);
        let trouble = self.trouble_of(part).map(|message| message.text(cx));
        labelled(label.clone(), cx)
            .child(Field::new(id, label, state).code().wrong(trouble.is_some()))
            .children(trouble.map(|trouble| alert(trouble, cx)))
    }

    fn check(
        &self,
        id: &'static str,
        label: Msg,
        is_on: bool,
        toggle: fn(&mut Editor),
        cx: &mut Context<Self>,
    ) -> Check {
        let label = label.text(cx);
        let panel = cx.entity();
        Check::new(id, label.clone(), is_on, move |_, _, cx| {
            panel.update(cx, |panel, cx| {
                if let Some(editor) = &mut panel.editor {
                    toggle(editor);
                    editor.trouble = None;
                    cx.notify();
                }
            });
        })
        .text(label)
    }

    fn show_the_value(&mut self, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        editor.is_value_shown = !editor.is_value_shown;
        let is_masked = !editor.is_value_shown;
        editor
            .value
            .update(cx, |value, cx| value.set_masked(is_masked, window, cx));
        cx.notify();
    }
}

fn pair(left: Div, right: Div) -> Div {
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(20.))
        .child(left.flex_1().flex_basis(px(0.)))
        .child(right.flex_1().flex_basis(px(0.)))
}

fn labelled(label: SharedString, _: &App) -> Div {
    div().flex().flex_col().gap(px(5.)).min_w_0().child(
        words(label)
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD),
    )
}

fn hint(text: SharedString, cx: &App) -> Div {
    div()
        .text_size(px(12.))
        .text_color(tokens(cx).muted)
        .child(words(text))
}

fn alert(text: SharedString, cx: &App) -> impl IntoElement + use<> {
    let tokens = tokens(cx);
    div()
        .id("cookie-alert")
        .test_support()
        .role(Role::Alert)
        .named(text.clone())
        .flex()
        .gap(px(7.))
        .text_size(px(12.))
        .text_color(tokens.red)
        .child(Icon::Warning.sized(15.).text_color(tokens.red))
        .child(words(text).min_w_0())
}
