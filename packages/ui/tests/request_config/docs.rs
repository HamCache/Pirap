use gpui_kit::{Modifiers, TestAppContext, point, px, size};
use pirap_domain::request::Request;

use crate::common::Opened;
use crate::common::requests::request;
use crate::{DOCS, open_list, shop};

const LINKED: &str = "[the guide](https://docs.example.test/orders)";

fn documented(docs: &str) -> Request {
    let mut written = request("List", "GET");
    docs.clone_into(&mut written.docs);
    written
}

impl Opened<'_> {
    fn click_words(&mut self, words: &str) {
        let place = self.cx.update(|window, _| {
            let shown = gpui_kit::base::test_support::texts(window);
            let found = shown
                .iter()
                .find(|text| text.text().replace('\u{200b}', "") == words);
            found.map(|text| text.bounds())
        });
        let bounds = place.unwrap_or_else(|| panic!("{words} is shown"));
        let place = point(bounds.left() + px(4.), bounds.center().y);
        self.cx.simulate_click(place, Modifiers::default());
        self.settle();
    }

    fn reaches(&mut self, id: &'static str) {
        for _ in 0..80 {
            if self.has(id) && self.is_focused(id) {
                return;
            }
            self.press("tab");
        }
        panic!("tab does not reach {id}: {:?}", self.labels());
    }
}

#[gpui_kit::test]
fn a_request_without_docs_says_so(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(DOCS);
    assert!(app.says("No documentation yet"));
    assert!(app.says(
        "Tell your team what this request does, what to prepare first, and what each answer means"
    ));
}

#[gpui_kit::test]
fn writing_starts_by_mouse_and_done_shows_the_result(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(DOCS);
    app.click("docs-start");
    app.write("# Orders");
    assert_eq!(app.request().docs, "# Orders");
    app.click("docs-editor-done");
    assert!(app.has("docs-edit"));
    assert!(!app.has("docs-editor-done"));
}

#[gpui_kit::test]
fn the_keyboard_edits_the_docs_and_command_s_saves_them(cx: &mut TestAppContext) {
    let shop = shop(documented("Old words"));
    let mut app = open_list(&shop, cx);
    app.section(DOCS);
    app.reaches("docs-edit");
    app.press("enter");
    app.replace("New words");
    assert_eq!(app.request().docs, "New words");
    assert!(app.says("Not saved. Press ⌘S to save"));
    app.press("cmd-s");
    assert!(app.page().item.draft.is_none());
    assert!(app.says("Saved"));
}

#[gpui_kit::test]
fn a_link_opens_in_the_browser(cx: &mut TestAppContext) {
    let shop = shop(documented(LINKED));
    let mut app = open_list(&shop, cx);
    app.section(DOCS);
    app.click_words("the guide");
    assert_eq!(
        shop.fakes.browser.opened(),
        ["https://docs.example.test/orders"]
    );
}

#[gpui_kit::test]
fn the_smallest_window_leaves_room_to_write(cx: &mut TestAppContext) {
    let shop = shop(documented("Words"));
    let mut app = open_list(&shop, cx);
    app.cx.simulate_resize(size(px(900.), px(624.)));
    app.section(DOCS);
    app.click("docs-edit");
    let shown = f32::from(app.labelled("Documentation").bounds().size.height);
    assert!(shown >= 60., "{shown}");
}
