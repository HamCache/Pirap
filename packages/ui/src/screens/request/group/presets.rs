use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use pirap_application::session::Preset;
use pirap_components::{Choice, Dropdown, KnownNames, Mark};
use pirap_domain::{Presets as Values, RequestKind};
use pirap_text::Msg;

use super::{GroupKind, hint};
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::TextBox;
use crate::screens::request::line::method_choices;
use crate::screens::request::model::{GroupPage, Page, RequestChange};
use crate::screens::request::sections::{Shown, Tab, dot_when, plain_row};

const FIRST_METHOD: &str = "GET";

pub(super) struct Presets {
    url: TextBox,
}

pub(super) fn presets_of(page: &Page) -> Values {
    let group = page.group.as_ref();
    group.map_or_else(Values::default, |page| page.group.presets.clone())
}

pub(super) fn are_own(presets: &Values) -> bool {
    presets.kind.is_some() || presets.method.is_some() || presets.url.is_some()
}

fn is_a_folder(page: &Page) -> bool {
    GroupKind::of(&page.item.path) == Some(GroupKind::Folder)
}

fn with_the_url(typed: &str, page: &Page) -> RequestChange {
    let url = (!typed.is_empty() || is_a_folder(page)).then(|| typed.to_owned());
    RequestChange::Presets(Values {
        url,
        ..presets_of(page)
    })
}

fn with_the_method(picked: &str, page: &Page) -> RequestChange {
    let method = (picked != FIRST_METHOD || is_a_folder(page)).then(|| picked.to_owned());
    RequestChange::Presets(Values {
        method,
        ..presets_of(page)
    })
}

pub(super) fn url_box(
    page: &Page,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) -> TextBox {
    TextBox::of_a_page(
        "preset-url",
        |_| true,
        |page| presets_of(page).url.unwrap_or_default(),
        |typed, page| Some(with_the_url(typed, page)),
        page,
        window,
        cx,
    )
}

fn kind_choice(cx: &Context<RequestScreen>) -> impl IntoElement + use<> {
    let http = Choice::new(
        RequestKind::Http,
        "HTTP",
        Msg::GroupPresetHttpAbout.text(cx),
    );
    Dropdown::new(
        "preset-kind",
        Msg::GroupPresetKind.text(cx),
        vec![http],
        Some(&RequestKind::Http),
        |_: &RequestKind, _, _| {},
    )
}

fn method_choice(
    presets: &Values,
    page: &Page,
    cx: &Context<RequestScreen>,
) -> impl IntoElement + use<> {
    let method = presets.method.as_deref().unwrap_or(FIRST_METHOD).to_owned();
    let (screen, page) = (cx.entity(), page.clone());
    Dropdown::new(
        "preset-method",
        Msg::GroupPresetMethod.text(cx),
        method_choices(&method, cx),
        Some(&method),
        move |picked: &String, _, cx| {
            let change = with_the_method(picked, &page);
            screen.update(cx, |screen, cx| screen.change(change, cx));
        },
    )
}

pub(super) fn rows(
    page: &Page,
    url: &TextBox,
    names: &KnownNames,
    cx: &mut Context<RequestScreen>,
) -> [AnyElement; 3] {
    let presets = presets_of(page);
    let narrow = |control: AnyElement| div().w(px(190.)).child(control);
    let kind = narrow(kind_choice(cx).into_any_element());
    let method = narrow(method_choice(&presets, page, cx).into_any_element());
    let url = url.field(Msg::GroupPresetUrl.text(cx), names);
    let url = div().w(px(320.)).child(url);
    let (has_method, has_url) = (presets.method.is_some(), presets.url.is_some());
    [
        plain_row(
            "preset-kind",
            Msg::GroupPresetKind,
            Msg::GroupPresetKindAbout,
            false,
            kind,
            cx,
        ),
        plain_row(
            "preset-method",
            Msg::GroupPresetMethod,
            Msg::GroupPresetMethodAbout,
            has_method,
            method,
            cx,
        ),
        plain_row(
            "preset-url",
            Msg::GroupPresetUrl,
            Msg::GroupPresetUrlAbout,
            has_url,
            url,
            cx,
        ),
    ]
}

pub(super) fn from_above(page: &GroupPage) -> Values {
    let above = &page.around.presets_above;
    let value = |preset: &Option<Preset>, first: &str| {
        let value = preset.as_ref().map(|preset| preset.value.clone());
        Some(value.unwrap_or_else(|| first.to_owned()))
    };
    Values {
        kind: Some(RequestKind::Http),
        method: value(&above.method, FIRST_METHOD),
        url: value(&above.url, ""),
        extra: page.group.presets.extra.clone(),
    }
}

pub(super) fn inherited(page: &GroupPage) -> Values {
    Values {
        extra: page.group.presets.extra.clone(),
        ..Values::default()
    }
}

impl Tab for Presets {
    fn mark(page: &Page) -> Mark {
        dot_when(are_own(&presets_of(page)))
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            url: url_box(page, window, cx),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.url.follow(page, window, cx);
    }

    fn revert(&mut self) {
        self.url.revert();
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        _: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let rows = rows(shown.page, &self.url, shown.names, cx);
        div()
            .id("group-presets-tab")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .pt(px(12.))
            .child(hint(&Msg::GroupPresetsAbout, cx))
            .children(rows)
            .into_any_element()
    }
}
