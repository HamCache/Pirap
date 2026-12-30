use glass_lab::glass::Material;
use glass_lab::lab::{Lab, Page};
use glass_lab::tokens::Scheme;
use gpui_kit::prelude::*;
use gpui_kit::{TestAppContext, VisualTestContext, px, size};

const PARTS: [&str; 6] = ["new", "import", "row-0", "new-flow", "flow-0", "flow-1"];

fn shown(page: Page, cx: &mut TestAppContext) -> Vec<&'static str> {
    cx.update(gpui_kit::init);
    let window = cx.open_window(size(px(1_280.), px(800.)), |window, cx| {
        let view = cx.new(|cx| Lab::new(Scheme::Dark, Material::Blur, page, window, cx));
        gpui_kit::base::Root::new(view, window, cx)
    });
    let mut view = VisualTestContext::from_window(window.into(), cx);
    view.refresh().expect("the frame draws");
    view.run_until_parked();
    PARTS
        .into_iter()
        .filter(|part| view.debug_bounds(part).is_some())
        .collect()
}

#[gpui_kit::test]
fn the_flows_page_lists_flows_and_no_requests(cx: &mut TestAppContext) {
    assert_eq!(shown(Page::Flows, cx), ["new-flow", "flow-0", "flow-1"]);
}

#[gpui_kit::test]
fn the_request_page_lists_requests_and_no_flows(cx: &mut TestAppContext) {
    assert_eq!(shown(Page::Request, cx), ["new", "import", "row-0"]);
}
