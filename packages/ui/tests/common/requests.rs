use gpui_kit::{ElementId, MouseDownEvent, MouseUpEvent, TestAppContext};
use pirap_domain::request::Request;
use pirap_domain::{DocPath, Document, Group, Settings};
use pirap_ui::screens::request::model::{Page, RequestChange, RequestCommand};
use pirap_ui::shared::{Command, Menu};

use super::shop::{Shop, dev, dev_document};
use super::{Opened, open};

pub fn path(text: &str) -> DocPath {
    text.parse().expect("test paths are valid")
}

pub fn in_orders(name: &str) -> DocPath {
    path(&format!("collections/orders/{name}.yaml"))
}

pub fn request(name: &str, method: &str) -> Request {
    Request {
        name: name.to_owned(),
        method: method.to_owned(),
        url: format!("http://shop.test/{name}"),
        ..Request::default()
    }
}

pub fn document(request: Request) -> Document {
    Document::Request(Box::new(request))
}

pub fn shop_with(requests: impl IntoIterator<Item = (DocPath, Request)>) -> Shop {
    let orders = Group {
        name: "Orders".to_owned(),
        order: vec!["list.yaml".to_owned(), "create.yaml".to_owned()],
        ..Group::default()
    };
    let fixed = [
        (dev(), dev_document()),
        (
            path("collections/orders/collection.yaml"),
            Document::Collection(orders),
        ),
    ];
    let requests = requests
        .into_iter()
        .map(|(path, request)| (path, document(request)));
    let shop = Shop::with(fixed.into_iter().chain(requests));
    shop.put_secret(&dev(), "api_token", "demo-token-not-real");
    shop
}

pub fn shop() -> Shop {
    shop_with([
        (in_orders("list"), request("List", "GET")),
        (in_orders("create"), request("Create", "POST")),
        (in_orders("cancel"), request("Cancel", "DELETE")),
    ])
}

pub fn open_requests<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let app = open(&shop.fakes, Settings::default(), cx);
    app.cx.executor().allow_parking();
    enter(shop, app)
}

pub fn enter<'a>(shop: &Shop, mut app: Opened<'a>) -> Opened<'a> {
    app.send(Command::OpenWorkspace(shop.root.clone()));
    assert_eq!(app.menu(), Menu::Request);
    app
}

impl Opened<'_> {
    pub fn row(&mut self, name: &str) -> usize {
        let shell = self.shell.clone();
        let rows = shell.read_with(self.cx, |shell, cx| {
            let menu = &shell.request.read(cx).model.menu;
            let titles = menu.tree.iter().map(|item| item.name.clone());
            titles.collect::<Vec<_>>()
        });
        let row = rows.iter().position(|title| title == name);
        row.unwrap_or_else(|| panic!("{name} is not in {rows:?}"))
    }

    pub fn click_row(&mut self, name: &str) {
        let row = self.row(name);
        self.click(("request", row));
    }

    pub fn click_arrow(&mut self, name: &str) {
        let row = self.row(name);
        self.click(("row-arrow", row));
    }

    pub fn tabs(&mut self) -> Vec<String> {
        let mut tabs = Vec::new();
        while self.has(("tab", tabs.len())) {
            let tab = self.find(("tab", tabs.len()));
            let mark = if tab.selected() == Some(true) {
                "*"
            } else {
                ""
            };
            tabs.push(format!("{}{mark}", tab.label().unwrap_or_default()));
        }
        tabs
    }

    pub fn click_twice(&mut self, id: impl Into<ElementId>) {
        let place = self.find(id).bounds().center();
        for click_count in [1, 2] {
            self.cx.simulate_event(MouseDownEvent {
                position: place,
                click_count,
                ..MouseDownEvent::default()
            });
            self.cx.simulate_event(MouseUpEvent {
                position: place,
                click_count,
                ..MouseUpEvent::default()
            });
            self.settle();
        }
    }

    pub fn page(&mut self) -> Page {
        let shell = self.shell.clone();
        let page = shell.read_with(self.cx, |shell, cx| {
            shell.request.read(cx).model.page.clone()
        });
        page.expect("a request is open")
    }

    pub fn change(&mut self, change: RequestChange) {
        let place = self.page().place.expect("a request has a place");
        self.send(Command::Request(RequestCommand::Edit { place, change }));
    }

    pub fn change_url(&mut self, url: &str) {
        self.change(RequestChange::Address(url.to_owned()));
    }

    pub fn shown_url(&mut self) -> String {
        self.page().request.address_line()
    }
}
