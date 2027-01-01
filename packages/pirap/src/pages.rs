use std::path::PathBuf;

use futures_channel::mpsc::unbounded;
use gpui_kit::{App, Focusable as _, IntoElement as _, Window};
use pirap_ui::desk::pages::{
    OpenedPage, PageEvent, PageToOpen, PageViews, WhyNoPage, keep_the_keys_of_the_app,
};
use pirap_webview::{LockedPage, PageView, WhyClosed};

pub struct WebPages {
    pub rules_folder: PathBuf,
}

impl PageViews for WebPages {
    fn open(
        &self,
        page: PageToOpen,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<OpenedPage, WhyNoPage> {
        let (tell, events) = unbounded();
        let page = LockedPage {
            document: page.document,
            allowed: page.allowed,
            rules_folder: self.rules_folder.clone(),
        };
        let web = PageView::open(page, move |event| {
            if let Some(event) = for_the_tab(event) {
                let _ = tell.unbounded_send(event);
            }
        })
        .map_err(why)?;
        let view = web.in_window(window, cx).map_err(why)?;
        keep_the_keys_of_the_app(&view);
        let focus = view.focus_handle(cx);
        Ok(OpenedPage {
            draw: Box::new(move || {
                let _stays_open = &web;
                view.clone().into_any_element()
            }),
            focus,
            events,
        })
    }
}

fn for_the_tab(event: pirap_webview::PageEvent) -> Option<PageEvent> {
    match event {
        pirap_webview::PageEvent::Drawn => None,
        pirap_webview::PageEvent::Blocked(host) => Some(PageEvent::Blocked(host)),
        pirap_webview::PageEvent::Closed(closed) => Some(PageEvent::Closed(why(closed))),
    }
}

fn why(closed: WhyClosed) -> WhyNoPage {
    match closed {
        WhyClosed::NoSwitch(_) | WhyClosed::NoRules => WhyNoPage::CannotBeLocked,
        WhyClosed::NoPlace | WhyClosed::ProcessEnded => WhyNoPage::NoPlace,
    }
}
