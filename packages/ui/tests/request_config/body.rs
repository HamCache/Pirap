use gpui_kit::TestAppContext;
use pirap_domain::request::Body;

use crate::common::requests::request;
use crate::{BODY, open_list, shop};

#[gpui_kit::test]
fn a_typed_body_is_in_the_request_and_marks_its_tab(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(BODY);
    app.write_in("Body", "[1]");
    let body = app.request().body;
    assert!(
        matches!(&body, Body::Raw { text, .. } if text == "[1]"),
        "{body:?}"
    );
    assert_eq!(app.section_name(BODY), "Body, filled in");
}
