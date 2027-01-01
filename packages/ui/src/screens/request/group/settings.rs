use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use pirap_application::session::NewName;
use pirap_components::{Choice, Dropdown, Mark, code};
use pirap_domain::request::ProxyChoice;
use pirap_text::Msg;

use super::overview::folder_in_the_workspace;
use super::{hint, presets};
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::TextBox;
use crate::screens::request::model::{Page, RequestChange};
use crate::screens::request::sections::{
    Followed, Note, ProxyFields, ProxyOf, Shown, Tab, dot_when, noted_row, plain_row, proxy_row,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum From {
    Above,
    Here,
}

pub(super) struct FolderSettings {
    name: TextBox,
    url: TextBox,
    pub(super) fields: ProxyFields,
    followed: Followed,
}

fn name_of(page: &Page) -> String {
    let group = page.group.as_ref();
    group.map_or_else(String::new, |page| page.group.name.clone())
}

fn kept_name(typed: &str, page: &Page) -> Result<String, Msg> {
    if typed == name_of(page) {
        return Ok(typed.to_owned());
    }
    let name = typed.trim();
    if name.is_empty() {
        return Err(Msg::GroupFolderNameMissing);
    }
    if NewName::parse(name).is_err() {
        return Err(Msg::EnvironmentNameInvalid);
    }
    let group = page.group.as_ref();
    let beside = group.map(|group| &group.around.names_beside);
    if beside.is_some_and(|names| names.contains(&name.to_lowercase())) {
        return Err(Msg::EnvironmentNameTaken);
    }
    Ok(name.to_owned())
}

fn name_box(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> TextBox {
    TextBox::kept_as(
        "folder-name",
        |typed, page| kept_name(typed, page).ok(),
        name_of,
        |typed, _| Some(RequestChange::GroupName(typed.to_owned())),
        page,
        window,
        cx,
    )
}

fn place_row(page: &Page, cx: &Context<RequestScreen>) -> AnyElement {
    let folder = folder_in_the_workspace(&page.item.path);
    let count = page
        .group
        .as_ref()
        .map_or(0, |group| group.around.counts.requests);
    let place = div()
        .max_w(px(320.))
        .child(code(format!("{folder}/")).truncate());
    let note = Note::About(Msg::GroupFolderRequests {
        count: count.to_string(),
    });
    noted_row(
        "folder-place",
        Msg::GroupFolderPlace,
        note,
        false,
        place,
        cx,
    )
}

fn presets_choice(
    page: &Page,
    from: From,
    cx: &Context<RequestScreen>,
) -> impl IntoElement + use<> {
    let choices = vec![
        Choice::new(
            From::Above,
            Msg::GroupPresetsInherit.text(cx),
            Msg::GroupPresetsInheritAbout.text(cx),
        ),
        Choice::new(
            From::Here,
            Msg::GroupPresetsOwn.text(cx),
            Msg::GroupPresetsOwnAbout.text(cx),
        ),
    ];
    let (screen, group) = (cx.entity(), page.group.clone());
    let dropdown = Dropdown::new(
        "folder-presets",
        Msg::GroupFolderPresets.text(cx),
        choices,
        Some(&from),
        move |picked: &From, _, cx| {
            let Some(group) = group.as_ref().filter(|_| *picked != from) else {
                return;
            };
            let next = match picked {
                From::Above => presets::inherited(group),
                From::Here => presets::from_above(group),
            };
            screen.update(cx, |screen, cx| {
                screen.change(RequestChange::Presets(next), cx);
            });
        },
    );
    div().w(px(240.)).child(dropdown)
}

impl FolderSettings {
    fn name_row(&self, shown: &Shown<'_>, cx: &Context<RequestScreen>) -> AnyElement {
        let refused = kept_name(&self.name.typed(cx), shown.page).err();
        let is_wrong = refused.is_some();
        let note = refused.map_or(Note::About(Msg::GroupFolderNameAbout), Note::Wrong);
        let field = self.name.field(Msg::GroupFolderName.text(cx), shown.names);
        let field = div().w(px(320.)).child(field.wrong(is_wrong));
        noted_row("folder-name", Msg::GroupFolderName, note, false, field, cx)
    }
}

impl Tab for FolderSettings {
    fn mark(page: &Page) -> Mark {
        let has_presets = presets::are_own(&presets::presets_of(page));
        dot_when(has_presets || page.request.settings.proxy != ProxyChoice::Inherit)
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            name: name_box(page, window, cx),
            url: presets::url_box(page, window, cx),
            fields: ProxyFields::new(page, window, cx),
            followed: Followed::default(),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.name.follow(page, window, cx);
        self.url.follow(page, window, cx);
        self.fields.follow(page, window, cx);
    }

    fn revert(&mut self) {
        self.name.revert();
        self.url.revert();
        self.fields.revert();
    }

    fn draw(
        &mut self,
        mut shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let page = shown.page;
        let own = presets::presets_of(page);
        let from = if presets::are_own(&own) {
            From::Here
        } else {
            From::Above
        };
        let mut rows = vec![
            self.name_row(&shown, cx),
            place_row(page, cx),
            plain_row(
                "folder-presets",
                Msg::GroupFolderPresets,
                Msg::GroupFolderPresetsAbout,
                from == From::Here,
                presets_choice(page, from, cx),
                cx,
            ),
        ];
        if from == From::Here {
            rows.extend(presets::rows(page, &self.url, shown.names, cx));
        }
        rows.push(proxy_row(&page.request.settings, ProxyOf::Folder, cx));
        rows.extend(self.fields.rows(&mut shown, window, cx));
        let elsewhere = div()
            .pt(px(12.))
            .child(hint(&Msg::GroupFolderElsewhere, cx));
        rows.push(elsewhere.into_any_element());
        self.followed.around(rows, window, cx).into_any_element()
    }
}
