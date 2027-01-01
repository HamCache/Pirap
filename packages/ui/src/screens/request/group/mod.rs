pub(super) mod docs;
mod headers;
mod overview;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, Svg, Window, div, px};
use pirap_components::{ButtonKind, Mark, TabRow, chip, words};
use pirap_domain::{DocKind, DocPath};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::RequestScreen;
use super::model::{Page, RequestCommand};
use super::sections::{Section, Shown, Tab as _, draw_one, follow_one, marked_choice};

pub(super) use overview::folder_in_the_workspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GroupKind {
    Collection,
    Folder,
}

impl GroupKind {
    pub fn of(path: &DocPath) -> Option<Self> {
        match path.kind() {
            DocKind::Collection => Some(Self::Collection),
            DocKind::Folder => Some(Self::Folder),
            _ => None,
        }
    }

    pub fn name(self) -> Msg {
        match self {
            Self::Collection => Msg::GroupCollection,
            Self::Folder => Msg::GroupFolder,
        }
    }

    pub fn icon(self, cx: &App) -> Svg {
        match self {
            Self::Collection => Icon::Collection.sized(16.).text_color(tokens(cx).accent),
            Self::Folder => Icon::Folder.sized(16.).text_color(tokens(cx).muted),
        }
    }

    fn tabs(self) -> impl Iterator<Item = GroupTab> {
        let all: &[GroupTab] = match self {
            Self::Collection => &GroupTab::OF_A_COLLECTION,
            Self::Folder => &GroupTab::OF_A_FOLDER,
        };
        all.iter().copied().filter(|tab| tab.has_a_view())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupTab {
    Overview,
    Headers,
    Vars,
    Auth,
    Script,
    Presets,
    Proxy,
    Certificates,
    Secrets,
    Docs,
    Settings,
}

impl GroupTab {
    const OF_A_COLLECTION: [Self; 9] = [
        Self::Overview,
        Self::Headers,
        Self::Vars,
        Self::Auth,
        Self::Script,
        Self::Presets,
        Self::Proxy,
        Self::Certificates,
        Self::Secrets,
    ];

    const OF_A_FOLDER: [Self; 6] = [
        Self::Headers,
        Self::Vars,
        Self::Auth,
        Self::Script,
        Self::Docs,
        Self::Settings,
    ];

    fn has_a_view(self) -> bool {
        match self {
            Self::Overview | Self::Headers | Self::Auth | Self::Script | Self::Docs => true,
            Self::Vars
            | Self::Presets
            | Self::Proxy
            | Self::Certificates
            | Self::Secrets
            | Self::Settings => false,
        }
    }

    fn name(self) -> Msg {
        match self {
            Self::Overview => Msg::GroupOverview,
            Self::Headers => Msg::HeadersTab,
            Self::Vars => Msg::GroupVars,
            Self::Auth => Msg::AuthTab,
            Self::Script => Msg::ScriptTab,
            Self::Presets => Msg::GroupPresets,
            Self::Proxy => Msg::GroupProxy,
            Self::Certificates => Msg::GroupCertificates,
            Self::Secrets => Msg::GroupSecrets,
            Self::Docs => Msg::DocsTab,
            Self::Settings => Msg::ConfigTab,
        }
    }

    fn mark(self, page: &Page) -> Mark {
        match self {
            Self::Headers => headers::Headers::mark(page),
            Self::Auth => Section::Auth.mark(page),
            Self::Script => Section::Script.mark(page),
            Self::Docs => Section::Docs.mark(page),
            Self::Overview
            | Self::Vars
            | Self::Presets
            | Self::Proxy
            | Self::Certificates
            | Self::Secrets
            | Self::Settings => Mark::Nothing,
        }
    }
}

#[derive(Default)]
pub(super) struct GroupTabs {
    overview: Option<overview::Overview>,
    headers: Option<headers::Headers>,
}

impl GroupTabs {
    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        follow_one(&mut self.overview, page, window, cx);
        follow_one(&mut self.headers, page, window, cx);
    }
}

pub(super) fn hint(message: &Msg, cx: &App) -> AnyElement {
    words(message.text(cx))
        .flex_none()
        .px(px(16.))
        .pb(px(8.))
        .text_size(px(12.))
        .text_color(tokens(cx).muted)
        .into_any_element()
}

fn about_the_tab(message: &Msg, cx: &App) -> AnyElement {
    div()
        .flex_none()
        .pt(px(14.))
        .child(hint(message, cx))
        .into_any_element()
}

fn foot(actions: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_end()
        .min_h(px(46.))
        .px(px(16.))
        .children(actions)
        .into_any_element()
}

impl RequestScreen {
    pub(super) fn group_tab_of(&self, path: &DocPath) -> GroupTab {
        let mut shown = GroupKind::of(path).into_iter().flat_map(GroupKind::tabs);
        let remembered = self.group_tab.get(path).copied();
        remembered
            .or_else(|| shown.next())
            .unwrap_or(GroupTab::Headers)
    }

    pub(super) fn show_group_tab(
        &mut self,
        tab: GroupTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_typed(cx);
        let Some(page) = &self.model.page else {
            return;
        };
        self.group_tab.insert(page.item.path.clone(), tab);
        if let Some(editor) = &mut self.editor {
            editor.secrets.close_all(page, window, cx);
            editor.sections.revert();
            editor.sections.follow(page, window, cx);
            editor.group.follow(page, window, cx);
        }
        cx.notify();
    }

    pub(super) fn is_on_a_group(&self) -> bool {
        let page = self.model.page.as_ref();
        page.is_some_and(|page| GroupKind::of(&page.item.path).is_some())
    }

    pub(super) fn point_at_header_of_a_group(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_group_tab(GroupTab::Headers, window, cx);
        if let Some((page, editor)) = self.model.page.as_ref().zip(self.editor.as_mut()) {
            let headers = &mut editor.group.headers;
            headers
                .get_or_insert_with(|| headers::Headers::new(page, window, cx))
                .point_at(row, window, cx);
        }
    }

    pub(super) fn group_page(
        &mut self,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(kind) = GroupKind::of(&page.item.path) else {
            return div().into_any_element();
        };
        let shown = self.group_tab_of(&page.item.path);
        let content = self.content_of_a_group(shown, page, window, cx);
        let screen = cx.entity();
        let list = match kind {
            GroupKind::Collection => Msg::GroupSectionsOfACollection,
            GroupKind::Folder => Msg::GroupSectionsOfAFolder,
        };
        let tabs = TabRow::new(
            "group-section",
            list.text(cx),
            kind.tabs()
                .map(|tab| marked_choice(tab, &tab.name(), tab.mark(page), cx))
                .collect(),
            shown,
            move |tab: &GroupTab, window, cx| {
                screen.update(cx, |screen, cx| screen.show_group_tab(*tab, window, cx));
            },
        );
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.header_of_a_group(kind, page, cx))
            .child(tabs)
            .child(div().flex_1().min_h_0().flex().flex_col().children(content))
            .into_any_element()
    }

    fn content_of_a_group(
        &mut self,
        tab: GroupTab,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.editor.as_mut()?;
        let shown = Shown {
            page,
            names: &editor.names,
            secrets: &mut editor.secrets,
        };
        let (sections, group) = (&mut editor.sections, &mut editor.group);
        match tab {
            GroupTab::Headers => Some(draw_one(&mut group.headers, shown, window, cx)),
            GroupTab::Auth => Some(sections.draw(Section::Auth, shown, window, cx)),
            GroupTab::Script => Some(sections.draw(Section::Script, shown, window, cx)),
            GroupTab::Docs => Some(sections.draw(Section::Docs, shown, window, cx)),
            GroupTab::Overview if sections.is_writing_docs() => {
                Some(sections.draw(Section::Docs, shown, window, cx))
            }
            GroupTab::Overview => {
                let facts = Shown {
                    page,
                    names: shown.names,
                    secrets: &mut *shown.secrets,
                };
                let facts = draw_one(&mut group.overview, facts, window, cx);
                let docs = sections.draw(Section::Docs, shown, window, cx);
                Some(overview::beside_each_other(facts, docs))
            }
            GroupTab::Vars
            | GroupTab::Presets
            | GroupTab::Proxy
            | GroupTab::Certificates
            | GroupTab::Secrets
            | GroupTab::Settings => None,
        }
    }

    fn header_of_a_group(
        &self,
        kind: GroupKind,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = &page.item.path;
        let has_draft = page.item.draft.is_some();
        let place = match kind {
            GroupKind::Folder if !page.groups.is_empty() => Msg::GroupFolderIn {
                names: page.groups.join(" / "),
            },
            GroupKind::Collection | GroupKind::Folder => kind.name(),
        };
        let restore = has_draft.then(|| {
            self.does(
                "restore-request",
                Msg::RequestRestore,
                RequestCommand::AskToDiscard(path.clone()),
                cx,
            )
        });
        let save_kind = if has_draft {
            ButtonKind::Save
        } else {
            ButtonKind::Plain
        };
        let save = self.does(
            "save-request",
            Msg::CommonSave,
            RequestCommand::Save(path.clone()),
            cx,
        );
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .pt(px(12.))
            .pb(px(8.))
            .child(div().flex_none().child(kind.icon(cx)))
            .child(
                words(self.name(&page.item.name, cx))
                    .min_w_0()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .truncate(),
            )
            .child(
                words(place.text(cx))
                    .min_w_0()
                    .flex_shrink(3.)
                    .text_color(tokens(cx).muted)
                    .truncate(),
            )
            .children(has_draft.then(|| chip(Msg::GroupDraft.text(cx), cx)))
            .child(div().flex_1())
            .children(restore)
            .child(save.kind(save_kind).disabled(!has_draft))
            .into_any_element()
    }
}
