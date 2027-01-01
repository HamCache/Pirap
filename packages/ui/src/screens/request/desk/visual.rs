use std::rc::Rc;

use gpui_kit::{Context, Window};
use pirap_application::ports::Visual;
use pirap_domain::DocPath;

use crate::desk::Desk;
use crate::desk::pages::PageToOpen;
use crate::screens::request::outcome::{Got, Reply};

#[derive(Default)]
pub(super) struct Visuals {
    looked_at: Option<LookedAt>,
}

struct LookedAt {
    got: Got,
    page: Option<Rc<PageToOpen>>,
}

impl Visuals {
    pub fn page_of(&self, reply: &Reply) -> Option<Rc<PageToOpen>> {
        let Reply::Answered(got) = reply else {
            return None;
        };
        let looked_at = self.looked_at.as_ref();
        looked_at.filter(|it| it.got == *got)?.page.clone()
    }

    fn start(&mut self, got: &Got) -> bool {
        let is_known = (self.looked_at.as_ref()).is_some_and(|it| it.got == *got);
        if !is_known {
            self.looked_at = Some(LookedAt {
                got: got.clone(),
                page: None,
            });
        }
        !is_known
    }

    fn finish(&mut self, got: &Got, page: PageToOpen) {
        if let Some(it) = self.looked_at.as_mut().filter(|it| it.got == *got) {
            it.page = Some(Rc::new(page));
        }
    }
}

impl Desk {
    pub(super) fn look_at_the_page(
        &mut self,
        path: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = self.key_of_request(path);
        let Some((key, open)) = key.zip(self.open.as_mut()) else {
            return;
        };
        let Reply::Answered(got) = open.request.sends.reply(&key) else {
            return;
        };
        let Some(drawn) = &got.scripts.visual else {
            return;
        };
        let Visual::Page(page) = &drawn.visual else {
            return;
        };
        if !open.request.visuals.start(&got) {
            self.show_requests(window, cx);
            return;
        }
        let (script, page) = (drawn.script(), page.clone());
        self.in_background(
            window,
            cx,
            move |session| {
                let (access, trouble) = match session.page_access(&script, &page) {
                    Ok(access) => (access, None),
                    Err(error) => (Default::default(), Some(error)),
                };
                let page = PageToOpen {
                    document: access.document(&page),
                    allowed: access.allowed,
                };
                (page, trouble)
            },
            move |desk, (page, trouble), window, cx| {
                if let Some(error) = trouble {
                    desk.complain(&error, cx);
                }
                if let Some(open) = &mut desk.open {
                    open.request.visuals.finish(&got, page);
                }
                desk.show_requests(window, cx);
            },
        );
    }
}
