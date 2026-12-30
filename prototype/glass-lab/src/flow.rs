use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BoxShadow, Context, Entity, FontWeight, SharedString, Window, div, px,
};
use gpui_kit_assets::IconName;
use jellyflow::{
    CanvasPoint, CanvasProfile, CanvasRect, CanvasSize, Edge, EdgeAnchor, EdgeLabelPlacement,
    EdgeMarkerKind, EdgeRoute, Graph, GraphStore, HandlePosition, MiniMapPlacement, Node, NodeId,
    Port, PortDirection, PortId,
};
use jellyflow_gpui_kit::{
    CanvasAppearance, CanvasBackground, CanvasTheme, FlowCanvas, NodeRenderContext, node_renderer,
};

use crate::tokens::{MONO, Scheme, Tokens, alpha};

pub const BOX_COUNT: usize = 60;
const BOXES_PER_COLUMN: usize = 10;
const COLUMN_GAP: f32 = 470.;
const LABEL_OFFSET: f32 = -22.;
const PORT_RADIUS: f32 = 7.;

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Start(&'static str),
    Request {
        number: String,
        method: &'static str,
        name: &'static str,
        note: &'static str,
    },
    Condition {
        number: String,
        name: &'static str,
        note: &'static str,
    },
    Repeat {
        number: String,
        name: &'static str,
        note: &'static str,
    },
    Wait {
        number: String,
        name: &'static str,
    },
    Failed(&'static str),
}

pub type Store = GraphStore<Step, (), ()>;
pub type Canvas = FlowCanvas<Store>;

struct Column<'a> {
    graph: &'a mut Graph<Step>,
    left: f32,
}

impl Column<'_> {
    fn add(&mut self, step: Step, x: f32, y: f32, width: f32, height: f32) -> NodeId {
        self.graph.add_node(
            Node::new("step", CanvasPoint::new(self.left + x, y), step)
                .with_fixed_size(CanvasSize::new(width, height)),
        )
    }

    fn port(
        &mut self,
        node: NodeId,
        key: &str,
        direction: PortDirection,
        side: HandlePosition,
    ) -> PortId {
        self.graph
            .add_port(Port::new(node, key, direction).with_side(side))
    }

    fn input(&mut self, node: NodeId) -> PortId {
        self.port(node, "in", PortDirection::In, HandlePosition::Top)
    }

    fn output(&mut self, node: NodeId) -> PortId {
        self.port(node, "out", PortDirection::Out, HandlePosition::Bottom)
    }

    fn connect(
        &mut self,
        (source, output): (NodeId, PortId),
        (target, input): (NodeId, PortId),
        label: Option<&str>,
    ) {
        let edge = Edge::with_anchors(
            source,
            EdgeAnchor::Port(output),
            target,
            EdgeAnchor::Port(input),
            (),
        )
        .with_target_marker(EdgeMarkerKind::Arrow);
        self.graph.add_edge(match label {
            Some(label) => {
                edge.with_label(label)
                    .with_label_placement(EdgeLabelPlacement::AlongPath {
                        progress: 0.5,
                        normal_offset: LABEL_OFFSET,
                        tangent_offset: 0.,
                    })
            }
            None => edge,
        });
    }
}

fn add_column(graph: &mut Graph<Step>, index: usize) {
    let request = |number: &str, method, name, note| Step::Request {
        number: number.to_owned(),
        method,
        name,
        note,
    };
    let mut column = Column {
        graph,
        left: index as f32 * COLUMN_GAP,
    };
    let start = column.add(Step::Start("Start"), 60., 0., 62., 24.);
    let sign_up = column.add(
        request("1", "POST", "Sign up", "Copied from Auth"),
        0.,
        45.,
        182.,
        46.,
    );
    let created = column.add(
        Step::Condition {
            number: "2".to_owned(),
            name: "status = 201",
            note: "Previous step's result",
        },
        0.,
        120.,
        182.,
        46.,
    );
    let order = column.add(
        request("3", "POST", "Create order", "Copied from Orders"),
        0.,
        195.,
        182.,
        46.,
    );
    let repeat = column.graph.add_node(Node::container_frame(
        "repeat",
        CanvasRect::new(
            CanvasPoint::new(column.left - 14., 270.),
            CanvasSize::new(210., 220.),
        ),
        Step::Repeat {
            number: "4".to_owned(),
            name: "Repeat until status = paid",
            note: "At most 10 rounds",
        },
    ));
    let round = column.add(Step::Start("Round start"), 50., 313., 82., 22.);
    let get = column.add(
        request("4.1", "GET", "Get order", "Copied from Orders"),
        0.,
        354.,
        182.,
        46.,
    );
    let wait = column.add(
        Step::Wait {
            number: "4.2".to_owned(),
            name: "Wait 500 ms",
        },
        0.,
        429.,
        182.,
        46.,
    );
    let receipt = column.add(
        request("5", "GET", "Receipt", "Copied from Orders"),
        0.,
        518.,
        182.,
        46.,
    );
    let failed = column.add(Step::Failed("End as failed"), 222., 162., 140., 36.);

    for member in [round, get, wait] {
        if let Some(node) = column.graph.nodes.get_mut(&member) {
            node.container = Some(repeat);
        }
    }

    let main = [start, sign_up, created, order, repeat, receipt];
    let mut previous = None;
    for node in main {
        let input = (node != start).then(|| column.input(node));
        let output = column.output(node);
        if let (Some(previous), Some(input)) = (previous, input) {
            let label = (node == order).then_some("Yes");
            column.connect(previous, (node, input), label);
        }
        previous = Some((node, output));
    }
    let no = column.port(created, "no", PortDirection::Out, HandlePosition::Right);
    let failed_input = column.input(failed);
    column.connect((created, no), (failed, failed_input), Some("No"));

    let round_output = column.output(round);
    let get_input = column.input(get);
    let get_output = column.output(get);
    let wait_input = column.input(wait);
    column.connect((round, round_output), (get, get_input), None);
    column.connect((get, get_output), (wait, wait_input), None);
}

pub fn sixty_boxes() -> Graph<Step> {
    let mut graph = Graph::new();
    for index in 0..BOX_COUNT / BOXES_PER_COLUMN {
        add_column(&mut graph, index);
    }
    graph
}

pub fn canvas(scheme: Scheme, cx: &mut Context<Canvas>) -> Canvas {
    let profile = profile();
    let store = cx.new(|_| {
        GraphStore::for_profile(&profile, sixty_boxes())
            .with_edge_defaults(EdgeRoute::default(), EdgeMarkerKind::Arrow)
    });
    FlowCanvas::new("flow", store, renderer(scheme), cx)
        .with_profile(profile)
        .with_appearance(appearance(scheme))
        .with_minimap_placement(MiniMapPlacement::BottomRight)
}

fn profile() -> CanvasProfile {
    let mut profile = CanvasProfile::workflow();
    profile.connection.show_node_connect_handles = false;
    profile.connection.acquire_radius_px = PORT_RADIUS;
    profile.connection.release_radius_px = PORT_RADIUS * 2.;
    profile
}

pub fn set_scheme(canvas: &mut Canvas, scheme: Scheme, cx: &mut Context<Canvas>) {
    canvas.set_appearance(appearance(scheme), cx);
    canvas.set_node_renderer(renderer(scheme), cx);
}

fn appearance(scheme: Scheme) -> CanvasAppearance {
    let tokens = scheme.tokens();
    let mut theme = match scheme {
        Scheme::Light => CanvasTheme::light(),
        Scheme::Dark => CanvasTheme::dark(),
    }
    .with_background(tokens.sunk.into())
    .with_accent(tokens.accent.into())
    .with_grid(alpha(tokens.muted, 0.3));
    theme.edges.flow = alpha(tokens.muted, 0.85);
    theme.labels.text = tokens.ink.into();
    theme.labels.background = tokens.sunk.into();
    theme.labels.border = tokens.sunk.into();
    let mut appearance = CanvasAppearance::default().with_theme(theme);
    appearance.background = CanvasBackground::dots(20., 1.);
    appearance
}

fn renderer(scheme: Scheme) -> jellyflow_gpui_kit::NodeRenderer<Store> {
    let tokens = scheme.tokens();
    node_renderer(
        move |store: &Entity<Store>, ctx, _: &mut Window, cx: &mut App| {
            let store = store.read(cx);
            let graph = store.graph();
            let Some(node) = graph.nodes.get(&ctx.item.id) else {
                return div().into_any_element();
            };
            let ports = graph
                .node_ports(node.id)
                .map(|port| (port.id, port.resolved_side()))
                .collect::<Vec<_>>();
            step_box(&node.data, &ports, ctx, &tokens)
        },
    )
}

fn method_color(method: &str, tokens: &Tokens) -> gpui_kit::Rgba {
    match method {
        "GET" => tokens.accent,
        "PUT" => tokens.violet,
        "DEL" => tokens.red,
        "WS" | "SSE" => tokens.green,
        _ => tokens.amber,
    }
}

fn step_box(
    step: &Step,
    ports: &[(PortId, HandlePosition)],
    ctx: &NodeRenderContext,
    tokens: &Tokens,
) -> AnyElement {
    let size = |value: f32| px(ctx.scale_px(value));
    let selected = ctx.item.selected;
    let frame = div().relative().size_full().text_size(size(11.5));
    let words = |name: &'static str, note: Option<&'static str>| {
        div()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink)
                    .child(name),
            )
            .children(note.map(|note| {
                div()
                    .text_size(size(10.))
                    .text_color(tokens.muted)
                    .child(note)
            }))
    };
    let number = |number: &str| {
        div()
            .font_family(MONO)
            .text_size(size(10.5))
            .text_color(tokens.muted)
            .child(SharedString::from(number.to_owned()))
    };
    let card = || {
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(size(7.))
            .px(size(10.))
            .rounded(size(10.))
            .bg(tokens.panel)
            .border_1()
            .border_color(if selected { tokens.accent } else { tokens.line })
            .when(selected, |card| {
                card.shadow(vec![
                    BoxShadow::new(px(0.), px(0.), alpha(tokens.accent, 0.28))
                        .spread_radius(px(3.)),
                ])
            })
    };
    let body = match step {
        Step::Start(name) => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(tokens.tint)
            .text_size(size(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tokens.accent)
            .child(*name),
        Step::Request {
            number: label,
            method,
            name,
            note,
        } => card()
            .child(number(label))
            .child(
                div()
                    .font_family(MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_size(size(9.5))
                    .text_color(method_color(method, tokens))
                    .child(*method),
            )
            .child(words(name, Some(note))),
        Step::Condition {
            number: label,
            name,
            note,
        } => card()
            .child(number(label))
            .child(
                Icon::from(IconName::Split)
                    .size(size(14.))
                    .text_color(tokens.violet),
            )
            .child(words(name, Some(note))),
        Step::Wait {
            number: label,
            name,
        } => card().child(number(label)).child(words(name, None)),
        Step::Failed(name) => card().rounded_full().child(words(name, None)),
        Step::Repeat {
            number: label,
            name,
            note,
        } => div()
            .size_full()
            .flex()
            .items_start()
            .gap(size(7.))
            .px(size(10.))
            .py(size(6.))
            .rounded(size(12.))
            .border_1()
            .border_dashed()
            .border_color(alpha(tokens.violet, 0.7))
            .bg(alpha(tokens.violet, 0.08))
            .child(number(label))
            .child(words(name, Some(note))),
    };
    let handle = 8.;
    let dots = ports.iter().map(|(port, side)| {
        let dot = ctx.track_port(
            *port,
            *side,
            div()
                .size(size(handle))
                .rounded_full()
                .bg(tokens.muted)
                .border_1()
                .border_color(tokens.sunk),
        );
        let width = ctx.item.screen_size.width;
        let height = ctx.item.screen_size.height;
        let half = ctx.scale_px(handle) / 2.;
        let (left, top) = match side {
            HandlePosition::Top => (width / 2., 0.),
            HandlePosition::Bottom => (width / 2., height),
            HandlePosition::Left => (0., height / 2.),
            HandlePosition::Right => (width, height / 2.),
        };
        div()
            .absolute()
            .left(px(left - half))
            .top(px(top - half))
            .child(dot)
    });
    frame.child(body).children(dots).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_graph_has_sixty_valid_boxes_with_repeat_frames() {
        let graph = sixty_boxes();
        assert_eq!(graph.nodes.len(), BOX_COUNT);
        assert_eq!(graph.validate(), Ok(()));
        let frames = graph.nodes.values().filter(|node| node.is_container);
        assert_eq!(frames.count(), BOX_COUNT / BOXES_PER_COLUMN);
        let members = graph.nodes.values().filter(|node| node.container.is_some());
        assert_eq!(members.count(), 3 * BOX_COUNT / BOXES_PER_COLUMN);
    }
}
