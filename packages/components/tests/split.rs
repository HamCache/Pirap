mod common;

use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Bounds, Context, Entity, Pixels, Subscription, TestAppContext, Window, div, point, px, size,
};
use pirap_components::{
    Split, SplitDirection, SplitEvent, SplitPanes, SplitShares, VariableField, VariableText,
};

use common::{Page, middle, open};

const USUAL: SplitShares = SplitShares {
    side_by_side: 0.4,
    stacked: 0.6,
};

struct Panes {
    split: Entity<Split>,
    text: Entity<VariableText>,
    heard: Vec<SplitShares>,
    _hears: Subscription,
}

impl Panes {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let split = cx.new(|cx| Split::new(USUAL, cx));
        let hears = cx.subscribe(&split, |panes, _, SplitEvent::Moved(shares), _| {
            panes.heard.push(*shares);
        });
        Self {
            split,
            text: cx.new(|cx| VariableText::new("text", window, cx)),
            heard: Vec::new(),
            _hears: hears,
        }
    }
}

impl Render for Panes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::base::TestSupportExt as _;
        let first = div()
            .id("first")
            .test_support()
            .size_full()
            .child(VariableField::new("url", "URL", &self.text));
        let second = div().id("second").test_support().size_full();
        let panes = SplitPanes::new("panes", "Request and answer", &self.split, first, second)
            .stacked_under(700.)
            .widths_at_least(300., 200.)
            .heights_at_least(150., 100.);
        div().size_full().child(panes)
    }
}

impl Page<'_, Panes> {
    fn sides(&mut self) -> (Bounds<Pixels>, Bounds<Pixels>) {
        (self.bounds("first"), self.bounds("second"))
    }

    fn first_width(&mut self) -> f32 {
        self.bounds("first").size.width.into()
    }

    fn share(&mut self, direction: SplitDirection) -> f32 {
        let split = self.view.read_with(self.cx, |panes, _| panes.split.clone());
        split.read_with(self.cx, |split, _| split.shares().of(direction))
    }

    fn heard(&mut self) -> usize {
        self.view
            .update(self.cx, |panes, _| std::mem::take(&mut panes.heard).len())
    }

    fn resize(&mut self, width: f32, height: f32) {
        self.cx.simulate_resize(size(px(width), px(height)));
        self.settle();
    }
}

fn page(cx: &mut TestAppContext, width: f32) -> Page<'_, Panes> {
    open(cx, (width, 600.), Panes::new)
}

#[gpui_kit::test]
fn the_mouse_moves_the_handle_and_tells_once(cx: &mut TestAppContext) {
    let mut page = page(cx, 1000.);
    assert_eq!(page.first_width(), 400.);
    let handle = middle(page.bounds("panes-handle"));
    page.drag(handle, point(handle.x + px(120.), handle.y));
    assert_eq!(page.first_width(), 520.);
    assert_eq!(page.heard(), 1);
    assert_eq!(page.share(SplitDirection::Stacked), USUAL.stacked);
    page.press("right");
    assert_eq!(page.first_width(), 530., "a press gives it the keyboard");
}

#[gpui_kit::test]
fn both_panes_keep_their_smallest_width(cx: &mut TestAppContext) {
    let mut page = page(cx, 1000.);
    let handle = middle(page.bounds("panes-handle"));
    page.drag(handle, point(px(5.), handle.y));
    assert_eq!(page.first_width(), 300.);
    let handle = middle(page.bounds("panes-handle"));
    page.drag(handle, point(px(990.), handle.y));
    assert_eq!(page.first_width(), 800.);
    page.resize(720., 600.);
    assert_eq!(page.first_width(), 520., "a smaller window keeps it too");
    page.resize(1000., 600.);
    assert_eq!(page.first_width(), 800., "and gives it back");
}

#[gpui_kit::test]
fn the_keyboard_moves_the_handle(cx: &mut TestAppContext) {
    let mut page = page(cx, 1000.);
    page.click("url");
    page.press("tab");
    page.press("right");
    page.press("right");
    page.press("left");
    assert_eq!(page.first_width(), 410.);
    assert_eq!(page.heard(), 3);
    page.press("up");
    assert_eq!(page.first_width(), 410., "up and down are for a stack");
    page.press("home");
    assert_eq!(page.first_width(), 300.);
    page.press("left");
    page.press("end");
    assert_eq!(page.first_width(), 800.);
    let (value, smallest, label) = page.cx.update(|window, _| {
        let handle = window.find("panes-handle");
        let label = handle.label().unwrap_or_default().to_owned();
        (handle.numeric_value(), handle.focused(), label)
    });
    assert_eq!(value, Some(80.));
    assert_eq!(smallest, Some(true));
    assert!(label.starts_with("Request and answer"), "{label}");
}

#[gpui_kit::test]
fn a_double_click_puts_the_handle_back(cx: &mut TestAppContext) {
    let mut page = page(cx, 1000.);
    page.click("url");
    page.press("tab");
    page.press("end");
    let handle = middle(page.bounds("panes-handle"));
    page.cx.update(|window, cx| {
        window.double_click("panes-handle", cx);
    });
    page.settle();
    assert_ne!(middle(page.bounds("panes-handle")), handle);
    assert_eq!(page.first_width(), 400.);
}

#[gpui_kit::test]
fn a_narrow_place_stacks_the_panes_with_their_own_share(cx: &mut TestAppContext) {
    let mut page = page(cx, 1000.);
    let (first, second) = page.sides();
    assert!(first.right() <= second.left());
    page.resize(699., 600.);
    let (first, second) = page.sides();
    assert!(first.bottom() <= second.top());
    assert_eq!(f32::from(first.size.width), 699.);
    assert_eq!(f32::from(first.size.height), 360.);
    page.click("url");
    page.press("tab");
    page.press("down");
    assert_eq!(f32::from(page.bounds("first").size.height), 370.);
    page.press("end");
    assert_eq!(f32::from(page.bounds("first").size.height), 500.);
    page.resize(700., 600.);
    assert_eq!(page.first_width(), 300.);
    assert_eq!(page.share(SplitDirection::SideBySide), 0.4);
}

#[gpui_kit::test]
fn a_place_too_small_for_both_shares_what_there_is(cx: &mut TestAppContext) {
    let mut page = page(cx, 699.);
    page.resize(600., 125.);
    let (first, second) = page.sides();
    assert_eq!(f32::from(first.size.height), 75.);
    assert!(f32::from(second.size.height) > 40.);
}

#[gpui_kit::test]
fn the_panes_still_take_typing(cx: &mut TestAppContext) {
    let mut page = page(cx, 1000.);
    page.click("url");
    page.press("end");
    page.write("!");
    let text = page.view.read_with(page.cx, |panes, cx| {
        panes.text.read(cx).text(cx).to_string()
    });
    assert_eq!(text, "text!");
}
