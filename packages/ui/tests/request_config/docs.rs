use gpui_kit::TestAppContext;

use crate::common::requests::request;
use crate::{DOCS, open_list, shop};

#[gpui_kit::test]
fn a_request_without_docs_says_so(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(DOCS);
    assert!(app.says("No documentation yet"));
}
