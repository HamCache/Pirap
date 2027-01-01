use std::cell::{Cell, RefCell};
use std::rc::Rc;

use futures_channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, MouseButton, Window, div, px};
use pirap_ui::desk::pages::{OpenedPage, PageEvent, PageToOpen, PageViews, WhyNoPage};

pub const FAKE_PAGE: &str = "fake-page";

#[derive(Default)]
pub struct FakePages {
    opened: RefCell<Vec<PageToOpen>>,
    tell: RefCell<Option<UnboundedSender<PageEvent>>>,
    refusal: Cell<Option<WhyNoPage>>,
    on_screen: Rc<()>,
    pressed: Rc<Cell<usize>>,
}

impl FakePages {
    pub fn that_refuse(why: WhyNoPage) -> Self {
        Self {
            refusal: Cell::new(Some(why)),
            ..Self::default()
        }
    }

    pub fn opened(&self) -> Vec<PageToOpen> {
        self.opened.borrow().clone()
    }

    pub fn obeys(&self) {
        self.refusal.set(None);
    }

    pub fn pressed(&self) -> usize {
        self.pressed.get()
    }

    pub fn alive(&self) -> usize {
        Rc::strong_count(&self.on_screen) - 1
    }

    pub fn tell(&self, event: PageEvent) {
        let tell = self.tell.borrow();
        let tell = tell.as_ref().expect("a page was opened");
        tell.unbounded_send(event).expect("the page is still open");
    }
}

impl PageViews for FakePages {
    fn open(
        &self,
        page: PageToOpen,
        _: &mut Window,
        cx: &mut App,
    ) -> Result<OpenedPage, WhyNoPage> {
        if let Some(why) = self.refusal.get() {
            return Err(why);
        }
        let (tell, events) = unbounded();
        self.tell.replace(Some(tell));
        let words = words_of(&page.document);
        self.opened.borrow_mut().push(page);
        let alive = self.on_screen.clone();
        let pressed = self.pressed.clone();
        let focus = cx.focus_handle();
        let draws = focus.clone();
        Ok(OpenedPage {
            draw: Box::new(move || {
                let _alive = &alive;
                let pressed = pressed.clone();
                div()
                    .id(FAKE_PAGE)
                    .test_support()
                    .track_focus(&draws)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, move |_, _, _| {
                        pressed.set(pressed.get() + 1);
                    })
                    .size_full()
                    .overflow_hidden()
                    .px(px(20.))
                    .py(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(words.iter().cloned())
                    .into_any_element()
            }),
            focus,
            events,
        })
    }
}

fn words_of(document: &str) -> Vec<String> {
    let body = document
        .split_once("</script>")
        .map_or(document, |(_, page)| page);
    let mut words = vec![String::new()];
    let mut is_in_a_tag = false;
    for letter in body.chars() {
        match letter {
            '<' => is_in_a_tag = true,
            '>' => is_in_a_tag = false,
            '\n' => words.push(String::new()),
            _ if is_in_a_tag => {}
            _ => words.last_mut().expect("there is a line").push(letter),
        }
    }
    words.retain(|line| !line.trim().is_empty());
    words
}
