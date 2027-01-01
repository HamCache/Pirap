use super::common::requests::open_requests;
use gpui_kit::TestAppContext;
use pirap_domain::{Group, HeaderEntry, Variable};
use pirap_ui::dev::states::variable;
use pirap_ui::screens::request::model::RequestChange;

use super::common::Opened;
use super::{
    AUTH, By, HEADERS, SCRIPT, collection, folder, on_disk, orders, refunds, shop_of_two_levels,
};

const KEY: &str = "made-up-9f8e7d6c5b4a39281706";
const IN_A_SCRIPT: &str = "made-up-1a2b3c4d5e6f70819203";
const IN_A_NOTE: &str = "made-up-0f1e2d3c4b5a69788796";
const TITLE: &str = "Save a credential in a workspace file?";

fn reads(app: &mut Opened<'_>, part: &str) -> bool {
    app.texts().iter().any(|text| text.contains(part))
}

fn with_a_key(note: &str) -> Vec<HeaderEntry> {
    let mut header = HeaderEntry::new("X-Api-Key", KEY);
    note.clone_into(&mut header.description);
    vec![header]
}

fn with_its_secret(group: Group) -> Group {
    Group {
        headers: vec![HeaderEntry::new("X-Api-Key", "{{x_api_key}}")],
        variables: vec![Variable::secret(variable("x_api_key"))],
        ..group
    }
}

#[gpui_kit::test]
fn a_key_on_the_page_of_a_group_becomes_a_secret_of_that_group(cx: &mut TestAppContext) {
    for (name, path, before) in [
        ("Refunds", refunds(), folder()),
        ("Orders", orders(), collection()),
    ] {
        let shop = shop_of_two_levels();
        let mut app = open_requests(&shop, cx);
        app.open_group(name);
        app.change(RequestChange::Headers(with_a_key("")));
        app.click("save-request");
        assert!(app.says(TITLE));
        assert!(
            reads(&mut app, &format!("secret variables of {name}")),
            "{:?}",
            app.texts()
        );

        shop.fakes.clock.advance_millis(300);
        app.click("move-and-save");

        let said = format!("1 value is now a secret variable of {name}");
        app.wait_until("the toast names the group", |app| reads(app, &said));
        assert_eq!(on_disk(&shop, &path), with_its_secret(before));
        app.close();
    }
}

#[gpui_kit::test]
fn each_place_to_fix_is_shown_on_the_page_of_the_group(cx: &mut TestAppContext) {
    for name in ["Refunds", "Orders"] {
        let shop = shop_of_two_levels();
        let mut app = open_requests(&shop, cx);
        app.open_group(name);
        let note = format!("Old password = \"{IN_A_NOTE}\"");
        app.change(RequestChange::Headers(with_a_key(&note)));
        app.change(RequestChange::AfterResponse(format!(
            "const a = 1;\nconst password = \"{IN_A_SCRIPT}\";"
        )));
        app.show_tab(AUTH, By::Mouse);
        app.click("save-request");

        shop.fakes.clock.advance_millis(300);
        app.click("move-and-save");

        let moved = format!("Moved 1 to secret variables of {name}.");
        assert!(reads(&mut app, &moved), "{:?}", app.texts());
        assert!(reads(&mut app, "Place 1 of 2:"));
        assert!(app.is_shown(SCRIPT));
        app.write("here ");
        let script = app.page().request.scripts.after_response.clone();
        assert!(script.contains("\nhere const password"), "line 2 has it");

        app.click("next-place");

        assert!(app.is_shown(HEADERS));
        app.write("now ");
        let note = app.page().request.headers[0].description.clone();
        assert!(note.contains("now "), "the description has the cursor");
        app.close();
    }
}
