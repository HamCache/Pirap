use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Role, SharedString, Window, div, px};
use pirap_application::session::{SecretOfACollection, SecretPlace};
use pirap_components::{Button, Columns, Mark, Named as _, Track, code, words};
use pirap_domain::{DocKind, DocPath, SecretSlot};
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::{GroupTab, hint, unclipped};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::{Page, RequestCommand};
use crate::screens::request::sections::{Followed, Shown, Tab};

const COLUMNS: Columns<3> = Columns {
    tracks: [Track::Share(1.), Track::Share(0.8), Track::Share(1.4)],
    padding: 16.,
    gap: 12.,
};
const DOTS: &str = "••••••••••••";

#[derive(Default)]
pub(super) struct SecretsKept {
    followed: Followed,
}

fn secrets_of(page: &Page) -> &[SecretOfACollection] {
    page.group.as_ref().map_or(&[], |page| &page.secrets)
}

fn with_capitals(field: &str) -> String {
    let words = field.split('_').map(|word| {
        let (first, rest) = word.split_at(word.len().min(1));
        first.to_ascii_uppercase() + rest
    });
    words.collect::<Vec<_>>().join(" ")
}

fn field_of(slot: &SecretSlot) -> &str {
    let slot = slot.as_str();
    slot.split_once('/').map_or(slot, |(_, field)| field)
}

fn name_of(secret: &SecretOfACollection, cx: &App) -> SharedString {
    match &secret.place {
        SecretPlace::Variable(name) => name.as_str().to_owned().into(),
        SecretPlace::Auth => with_capitals(field_of(&secret.slot)).into(),
        SecretPlace::Proxy => Msg::GroupProxyPassword.text(cx),
        SecretPlace::Certificate { host, .. } => {
            let host = match host.trim() {
                "" => Msg::GroupNoHost.text(cx).to_string(),
                host => host.to_owned(),
            };
            Msg::GroupPassphraseFor { host }.text(cx)
        }
    }
}

fn tab_of(secret: &SecretOfACollection) -> GroupTab {
    match &secret.place {
        SecretPlace::Variable(_) => GroupTab::Vars,
        SecretPlace::Auth => GroupTab::Auth,
        SecretPlace::Proxy if secret.path.kind() == DocKind::Folder => GroupTab::Settings,
        SecretPlace::Proxy => GroupTab::Proxy,
        SecretPlace::Certificate { .. } => GroupTab::Certificates,
    }
}

fn place_of(secret: &SecretOfACollection, page: &Page, cx: &App) -> SharedString {
    let place = tab_of(secret).name().text(cx);
    if secret.path == page.item.path {
        return place;
    }
    Msg::GroupPlaceInAFolder {
        folder: secret.title.clone(),
        place: place.to_string(),
    }
    .text(cx)
}

fn missing(cx: &App) -> AnyElement {
    let red = tokens(cx).red;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .child(Icon::Warning.sized(14.).text_color(red))
        .child(words(Msg::GroupSecretMissing.text(cx)).text_color(red))
        .into_any_element()
}

fn id_of(part: &str, secret: &SecretOfACollection) -> SharedString {
    format!("{part}-{}-{}", secret.path, secret.slot.as_str()).into()
}

fn enter_button(
    secret: &SecretOfACollection,
    name: &SharedString,
    cx: &Context<RequestScreen>,
) -> Option<AnyElement> {
    let tab = tab_of(secret);
    let path = secret.path.clone();
    let name = name.to_string();
    let button = tab.has_a_view().then(|| {
        Button::new(id_of("enter", secret), Msg::GroupSecretEnter.text(cx))
            .accessibility_label(Msg::GroupSecretEnterFor { name }.text(cx))
            .on_click(cx.listener(move |screen, _, window, cx| {
                screen.open_group_tab(&path, tab, window, cx);
            }))
    });
    button.map(IntoElement::into_any_element)
}

fn kept_elsewhere(
    secret: &SecretOfACollection,
    name: &SharedString,
    cx: &Context<RequestScreen>,
) -> Vec<AnyElement> {
    if secret.is_here {
        let said = Msg::GroupSecretHidden {
            name: name.to_string(),
        };
        let dots = div()
            .id(id_of("kept", secret))
            .role(Role::Label)
            .named(said.text(cx))
            .child(code(DOTS))
            .test_support();
        return vec![dots.into_any_element()];
    }
    let mut shown = vec![missing(cx)];
    shown.extend(enter_button(secret, name, cx));
    shown
}

fn row(
    secret: &SecretOfACollection,
    shown: &mut Shown<'_>,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    let page = shown.page;
    let name = name_of(secret, cx);
    let is_a_variable = matches!(secret.place, SecretPlace::Variable(_));
    let value = if is_a_variable || secret.path != page.item.path {
        kept_elsewhere(secret, &name, cx)
    } else {
        let field = shown
            .secrets
            .field(&name, &secret.slot, page, shown.names, window, cx);
        let missing = (!secret.is_here).then(|| missing(cx));
        missing.into_iter().chain([field]).collect()
    };
    let name = if is_a_variable {
        code(name).min_w_0().truncate().into_any_element()
    } else {
        words(name).min_w_0().truncate().into_any_element()
    };
    let place = words(place_of(secret, page, cx)).min_w_0().truncate();
    COLUMNS
        .row()
        .min_h(px(44.))
        .py(px(6.))
        .border_b_1()
        .border_color(tokens(cx).line)
        .child(COLUMNS.cell(0).child(name))
        .child(COLUMNS.cell(1).child(place))
        .child(unclipped(COLUMNS.cell(2)).gap(px(8.)).children(value))
        .into_any_element()
}

fn table_head(cx: &App) -> AnyElement {
    let labels = [
        Msg::GroupSecretName,
        Msg::GroupSecretPlace,
        Msg::GroupSecretValue,
    ];
    let labels = labels.map(|label| label.text(cx));
    COLUMNS.header(labels, 30., cx).into_any_element()
}

impl Tab for SecretsKept {
    fn mark(page: &Page) -> Mark {
        match secrets_of(page).len() {
            0 => Mark::Nothing,
            count => Mark::Count(digits(count as u64).into()),
        }
    }

    fn new(_: &Page, _: &mut Window, _: &mut Context<RequestScreen>) -> Self {
        Self::default()
    }

    fn follow(&mut self, _: &Page, _: &mut Window, _: &mut Context<RequestScreen>) {}

    fn draw(
        &mut self,
        mut shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let secrets = secrets_of(shown.page);
        let about = div().pt(px(12.));
        let about = about.child(hint(&Msg::GroupSecretsAbout, cx));
        let mut lines = vec![about.into_any_element()];
        if secrets.is_empty() {
            lines.push(hint(&Msg::GroupSecretsNone, cx));
        } else {
            lines.push(table_head(cx));
        }
        for secret in secrets {
            lines.push(row(secret, &mut shown, window, cx));
        }
        self.followed.around(lines, window, cx).into_any_element()
    }
}

impl RequestScreen {
    fn open_group_tab(
        &mut self,
        path: &DocPath,
        tab: GroupTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.model.page.as_ref();
        if page.is_some_and(|page| page.item.path == *path) {
            self.show_group_tab(tab, window, cx);
        } else {
            self.group_tab.insert(path.clone(), tab);
            self.send(RequestCommand::Show(path.clone()), cx);
        }
    }
}
