#[path = "../common/mod.rs"]
mod common;

#[cfg(test)]
mod answer;
#[cfg(test)]
mod auth;
#[cfg(test)]
mod body;
#[cfg(test)]
mod docs;
#[cfg(test)]
mod headers;
#[cfg(test)]
mod oauth;
#[cfg(test)]
mod params;
#[cfg(test)]
mod save_key;
#[cfg(test)]
mod script;
#[cfg(test)]
mod settings;

use std::time::{Duration, Instant};

use common::Opened;
use common::requests::{in_orders, open_requests, shop_with};
use common::shop::Shop;
use gpui_kit::base::test_support::ElementSnapshot;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{ElementId, Modifiers, MouseButton, TestAppContext};
use pirap_domain::request::Request;

const PARAMS: usize = 0;
const AUTH: usize = 1;
const HEADERS: usize = 2;
const BODY: usize = 3;
const SCRIPT: usize = 4;
const SETTINGS: usize = 5;
const DOCS: usize = 6;

fn shop(request: Request) -> Shop {
    shop_with([(in_orders("list"), request)])
}

fn open_list<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    app
}

impl Opened<'_> {
    fn section(&mut self, section: usize) {
        self.click(format!("request-section-{section}"));
    }

    fn section_name(&mut self, section: usize) -> String {
        self.label(format!("request-section-{section}"))
    }

    fn labelled(&mut self, label: &str) -> ElementSnapshot {
        let mut elements = self.cx.update(|window, _| window.elements());
        let of_an_editor = format!("{label}. Press Esc, then Tab to leave.");
        let is_named = |one: &ElementSnapshot, name: &str| one.label() == Some(name);
        let place = elements.iter().position(|one| is_named(one, &of_an_editor));
        let place = place.or_else(|| elements.iter().rposition(|one| is_named(one, label)));
        let place = place.unwrap_or_else(|| panic!("no {label} in {:?}", self.labels()));
        elements.swap_remove(place)
    }

    fn write_in(&mut self, label: &str, text: &str) {
        self.click_label(label);
        self.replace(text);
    }

    fn click_label(&mut self, label: &str) {
        let place = self.labelled(label).bounds().center();
        self.cx.simulate_click(place, Modifiers::default());
        self.settle();
    }

    fn click_slowly(&mut self, id: impl Into<ElementId>) {
        let place = self.find(id).bounds().center();
        let (button, held) = (MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_move(place, None, held);
        self.cx.simulate_mouse_down(place, button, held);
        self.settle();
        self.cx.simulate_mouse_up(place, button, held);
        self.settle();
    }

    fn is_inside(&mut self, pane: &'static str, id: &'static str) -> bool {
        let (pane, one) = (self.find(pane).bounds(), self.find(id).bounds());
        one.top() >= pane.top() && one.bottom() <= pane.bottom()
    }

    fn keyboard_shows(&mut self, pane: &'static str, key: &str, ids: &[&'static str]) {
        for id in ids {
            let is_reached = (0..200).any(|_| {
                self.press(key);
                self.has(*id) && self.is_focused(*id)
            });
            assert!(is_reached, "{key} never reaches {id}");
            assert!(self.is_inside(pane, id), "{id} is out of sight");
        }
    }

    fn one_slow_press_hides(&mut self, eye: &'static str, label: &str, secret: &str) {
        assert_eq!(self.shown_in(label), secret);
        assert_eq!(self.label(eye), format!("Hide {label}"));
        self.click_slowly(eye);
        for _ in 0..50 {
            self.settle();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(self.label(eye), format!("Show {label}"));
        assert!(self.shown_in(label).is_empty(), "{label} is shown again");
        self.click_slowly(eye);
        wait(self, "the next press shows it", |app| {
            app.shown_in(label) == secret
        });
        self.click_slowly(eye);
        assert!(self.shown_in(label).is_empty(), "{label} is still shown");
    }

    fn shown_in(&mut self, label: &str) -> String {
        self.labelled(label).value().unwrap_or_default().to_owned()
    }

    fn request(&mut self) -> Request {
        self.page().request
    }
}

fn wait(app: &mut Opened<'_>, what: &str, is_so: impl Fn(&mut Opened<'_>) -> bool) {
    let started = Instant::now();
    loop {
        app.settle();
        if is_so(app) {
            return;
        }
        let is_late = started.elapsed() > Duration::from_secs(20);
        assert!(!is_late, "{what}: {:?}", app.texts());
        std::thread::sleep(Duration::from_millis(2));
    }
}
