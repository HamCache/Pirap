use gpui_kit::TestAppContext;

use crate::common::requests::request;
use crate::{SCRIPT, open_list, shop};

#[gpui_kit::test]
fn a_typed_script_is_in_the_request_and_marks_its_tab(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(SCRIPT);
    app.write_in("Post-response", "let a = 1;");
    assert_eq!(app.request().scripts.after_response, "let a = 1;");
    assert_eq!(app.section_name(SCRIPT), "Script, filled in");
}
