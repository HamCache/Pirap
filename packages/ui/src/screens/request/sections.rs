use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div};
use pirap_domain::DocPath;
use pirap_text::Msg;

use super::RequestScreen;
use super::model::Page;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Params,
    Auth,
    Headers,
    Body,
    Script,
    Settings,
    Docs,
}

impl Section {
    pub fn opens(self) -> Msg {
        match self {
            Self::Params => Msg::RequestOpenParams,
            Self::Auth => Msg::RequestOpenAuth,
            Self::Body => Msg::RequestOpenBody,
            Self::Script => Msg::RequestOpenScript,
            Self::Headers | Self::Settings | Self::Docs => Msg::RequestOpenSettings,
        }
    }
}

impl RequestScreen {
    pub fn attach(
        &mut self,
        _row: pirap_components::RowId,
        _written: String,
        _cx: &mut Context<Self>,
    ) {
    }

    pub(super) fn section_of(&self, path: &DocPath) -> Section {
        self.section.get(path).copied().unwrap_or_default()
    }

    pub(super) fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if let Some(page) = &self.model.page {
            self.section.insert(page.item.path.clone(), section);
            cx.notify();
        }
    }

    pub(super) fn sections(
        &mut self,
        page: &Page,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let _ = self.section_of(&page.item.path);
        div().size_full().into_any_element()
    }
}
