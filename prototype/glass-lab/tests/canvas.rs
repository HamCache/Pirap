use glass_lab::flow::{self, Canvas, Step};
use glass_lab::tokens::Scheme;
use gpui_kit::{
    Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
    size,
};
use jellyflow::{NodeId, PortDirection};

fn open(cx: &mut TestAppContext, scheme: Scheme) -> (VisualTestContext, Entity<Canvas>) {
    cx.update(gpui_kit::init);
    let window = cx.open_window(size(px(1_000.), px(760.)), move |_, cx| {
        flow::canvas(scheme, cx)
    });
    let canvas = window.root(cx).expect("the canvas is the root");
    let mut view = VisualTestContext::from_window(window.into(), cx);
    view.refresh().expect("the first frame draws");
    view.refresh()
        .expect("the second frame uses measured ports");
    (view, canvas)
}

fn named(view: &VisualTestContext, canvas: &Entity<Canvas>, wanted: &str) -> NodeId {
    view.read(|cx| {
        let graph = canvas.read(cx).source().read(cx).graph();
        let mut found: Vec<_> = graph
            .nodes
            .values()
            .filter(|node| match &node.data {
                Step::Request { name, .. }
                | Step::Condition { name, .. }
                | Step::Repeat { name, .. }
                | Step::Wait { name, .. } => *name == wanted,
                Step::Start(name) | Step::Failed(name) => *name == wanted,
            })
            .collect();
        found.sort_by(|left, right| left.pos.x.total_cmp(&right.pos.x));
        found[0].id
    })
}

fn drag(view: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    view.simulate_mouse_move(from, None, Modifiers::default());
    view.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for step in 1..=6 {
        let share = step as f32 / 6.;
        let at = point(
            from.x + (to.x - from.x) * share,
            from.y + (to.y - from.y) * share,
        );
        view.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::default());
        view.refresh().expect("a drag frame draws");
    }
    view.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    view.refresh().expect("the frame after the drop draws");
}

fn moves_a_box(cx: &mut TestAppContext, scheme: Scheme) {
    let (mut view, canvas) = open(cx, scheme);
    let id = named(&view, &canvas, "Receipt");
    let position = |view: &VisualTestContext| {
        view.read(|cx| canvas.read(cx).source().read(cx).graph().nodes[&id].pos)
    };
    let before = position(&view);
    let center = view
        .read(|cx| canvas.read(cx).node_screen_bounds(id, cx))
        .expect("the box is on screen")
        .center();
    drag(&mut view, center, center + point(px(60.), px(40.)));
    let after = position(&view);
    assert!(
        (after.x - before.x - 60.).abs() < 8.,
        "{before:?} {after:?}"
    );
    assert!(
        (after.y - before.y - 40.).abs() < 8.,
        "{before:?} {after:?}"
    );
}

#[gpui_kit::test]
fn a_box_follows_the_pointer_in_the_light_theme(cx: &mut TestAppContext) {
    moves_a_box(cx, Scheme::Light);
}

#[gpui_kit::test]
fn a_box_follows_the_pointer_in_the_dark_theme(cx: &mut TestAppContext) {
    moves_a_box(cx, Scheme::Dark);
}

fn connects_two_boxes(cx: &mut TestAppContext, scheme: Scheme) {
    let (mut view, canvas) = open(cx, scheme);
    let source = named(&view, &canvas, "Receipt");
    let target = named(&view, &canvas, "End as failed");
    let links = |view: &VisualTestContext| {
        view.read(|cx| {
            let graph = canvas.read(cx).source().read(cx).graph();
            graph
                .edges
                .values()
                .filter(|edge| edge.source == source && edge.target == target)
                .count()
        })
    };
    assert_eq!(links(&view), 0);
    let bounds = |view: &VisualTestContext, id| {
        view.read(|cx| canvas.read(cx).node_screen_bounds(id, cx))
            .expect("the box is on screen")
    };
    let (from, to) = (bounds(&view, source), bounds(&view, target));
    view.read(|cx| {
        let graph = canvas.read(cx).source().read(cx).graph();
        assert!(
            graph
                .node_ports(target)
                .any(|port| port.direction == PortDirection::In)
        );
    });
    drag(
        &mut view,
        point(from.center().x, from.bottom()),
        point(to.center().x, to.top()),
    );
    assert_eq!(links(&view), 1);
}

#[gpui_kit::test]
fn dragging_from_a_handle_connects_two_boxes_in_the_light_theme(cx: &mut TestAppContext) {
    connects_two_boxes(cx, Scheme::Light);
}

#[gpui_kit::test]
fn dragging_from_a_handle_connects_two_boxes_in_the_dark_theme(cx: &mut TestAppContext) {
    connects_two_boxes(cx, Scheme::Dark);
}

#[gpui_kit::test]
fn a_box_still_moves_when_the_zoom_shows_every_box(cx: &mut TestAppContext) {
    let (mut view, canvas) = open(cx, Scheme::Dark);
    view.update(|window, cx| {
        canvas.update(cx, |canvas, cx| {
            canvas.fit_content_avoiding_panel(None, 24., None, window, cx);
        });
    });
    view.refresh().expect("the zoomed frame draws");
    view.refresh().expect("the zoomed frame settles");
    let id = named(&view, &canvas, "Receipt");
    let position = |view: &VisualTestContext| {
        view.read(|cx| canvas.read(cx).source().read(cx).graph().nodes[&id].pos)
    };
    let zoom = view.read(|cx| canvas.read(cx).viewport().zoom);
    assert!(zoom < 0.5, "{zoom}");
    let before = position(&view);
    let center = view
        .read(|cx| canvas.read(cx).node_screen_bounds(id, cx))
        .expect("the box is on screen")
        .center();
    drag(&mut view, center, center + point(px(40.), px(30.)));
    let after = position(&view);
    assert!((after.x - before.x) * zoom > 25., "{before:?} {after:?}");
}
