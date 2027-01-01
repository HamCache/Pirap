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
use gpui_kit::{Modifiers, TestAppContext};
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
