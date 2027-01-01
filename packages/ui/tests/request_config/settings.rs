use gpui_kit::TestAppContext;

use crate::common::requests::request;
use crate::{SETTINGS, open_list, shop};

#[gpui_kit::test]
fn settings_go_back_to_the_first_values(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(SETTINGS);
    app.write_in("Timeout (ms)", "1500");
    assert_eq!(app.request().settings.timeout_ms, 1500);
    app.write_in("Timeout (ms)", "soon");
    assert_eq!(app.request().settings.timeout_ms, 1500);
    app.click("reset-settings");
    assert!(app.request().settings.is_default());
}
