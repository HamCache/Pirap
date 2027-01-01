mod common;

use common::requests::{document, in_orders, open_requests, path, request};
use common::shop::Shop;
use gpui_kit::TestAppContext;
use pirap_domain::{DocPath, Document, Group, HeaderEntry};

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn refunds() -> DocPath {
    path("collections/orders/refunds/folder.yaml")
}

fn shop_of_two_levels() -> Shop {
    let collection = Group {
        name: "Orders".to_owned(),
        headers: vec![
            HeaderEntry::new("Accept", "application/json"),
            HeaderEntry::new("X-Tenant", "shop"),
        ],
        ..Group::default()
    };
    let folder = Group {
        name: "Refunds".to_owned(),
        headers: vec![HeaderEntry::new("X-Reason", "refund")],
        ..Group::default()
    };
    Shop::with([
        (orders(), Document::Collection(collection)),
        (refunds(), Document::Folder(folder)),
        (in_orders("list"), document(request("List", "GET"))),
        (
            path("collections/orders/refunds/refund.yaml"),
            document(request("Refund", "POST")),
        ),
    ])
}

#[gpui_kit::test]
fn a_click_on_a_collection_opens_it_and_shows_its_page(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    assert_eq!(app.tabs(), ["Orders, preview*"]);
    assert_eq!(app.label("group-section-0"), "Headers 2");
    assert!(app.says("Collection"));
    assert!(app.has(("request", 1_usize)));
    assert!(!app.says("Params"));
}
