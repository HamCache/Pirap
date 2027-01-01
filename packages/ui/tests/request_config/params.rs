use gpui_kit::TestAppContext;
use pirap_domain::HeaderEntry;

use crate::common::requests::request;
use crate::{PARAMS, open_list, shop};

#[gpui_kit::test]
fn a_param_typed_in_the_table_is_in_the_url_and_the_other_way(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.change_url("http://shop.test/List?page=2");
    assert_eq!(app.section_name(PARAMS), "Params 1");
    assert_eq!(app.request().params, [HeaderEntry::new("page", "2")]);
    app.write_in("Value, row 1", "3");
    assert_eq!(app.shown_url(), "http://shop.test/List?page=3");
    app.click_label("Use row 1");
    assert_eq!(app.shown_url(), "http://shop.test/List");
    assert_eq!(app.section_name(PARAMS), "Params");
}

#[gpui_kit::test]
fn a_variable_of_the_path_gets_its_row_from_the_url(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    assert!(!app.has("path-value-id"));
    app.change_url("http://shop.test/orders/:id");
    app.write_in("Value of id", "1042");
    let rows = app.request().path_variables;
    assert_eq!(
        (rows[0].name.as_str(), rows[0].value.as_str()),
        ("id", "1042")
    );
    app.change_url("http://shop.test/orders");
    assert!(!app.has("path-value-id"));
}
