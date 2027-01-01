use std::collections::BTreeSet;
use std::fmt;

use futures_channel::mpsc::UnboundedReceiver;
use gpui_kit::{AnyElement, App, FocusHandle, NativeView, Window};
use pirap_application::ports::PageHost;

use crate::actions::{
    CloseTab, CloseWindow, NewRequest, NextTab, OpenSearch, PreviousTab, Quit, SendRequest,
    ShowMenuAt, StopRequest,
};

#[derive(Clone, PartialEq, Eq)]
pub struct PageToOpen {
    pub document: String,
    pub allowed: BTreeSet<PageHost>,
}

impl fmt::Debug for PageToOpen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageToOpen")
            .field("document_bytes", &self.document.len())
            .field("allowed", &self.allowed)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageEvent {
    Blocked(PageHost),
    Closed(WhyNoPage),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyNoPage {
    CannotBeLocked,
    NoPlace,
}

pub struct OpenedPage {
    pub draw: Box<dyn Fn() -> AnyElement>,
    pub focus: FocusHandle,
    pub events: UnboundedReceiver<PageEvent>,
}

pub trait PageViews {
    fn open(
        &self,
        page: PageToOpen,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<OpenedPage, WhyNoPage>;
}

pub fn keep_the_keys_of_the_app(view: &NativeView) {
    view.reserve_action::<ShowMenuAt>();
    view.reserve_action::<OpenSearch>();
    view.reserve_action::<NewRequest>();
    view.reserve_action::<CloseTab>();
    view.reserve_action::<CloseWindow>();
    view.reserve_action::<NextTab>();
    view.reserve_action::<PreviousTab>();
    view.reserve_action::<SendRequest>();
    view.reserve_action::<StopRequest>();
    view.reserve_action::<Quit>();
}
