use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, Hsla, PathBuilder, Pixels, Point, Rgba, Window, canvas, fill,
    linear_color_stop, linear_gradient, point, px, size,
};

use super::backdrop::between;

const STOPS: [(f32, u32); 4] = [
    (0., 0x6cc4ff),
    (0.28, 0x2b5fd8),
    (0.55, 0x16233a),
    (1., 0x6a4df0),
];
const THICKNESS: f32 = 1.;
const PIECES_OF_A_CORNER: u8 = 6;

pub fn rim(radius: f32) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| paint(bounds, radius, window),
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

fn at(share: f32) -> Hsla {
    let [r, g, b] = between(&STOPS, share);
    Rgba { r, g, b, a: 1. }.into()
}

struct Diagonal {
    origin: Point<Pixels>,
    length: Pixels,
}

impl Diagonal {
    fn share(&self, place: Point<Pixels>) -> f32 {
        ((place.x - self.origin.x) + (place.y - self.origin.y)) / self.length
    }
}

fn paint(bounds: Bounds<Pixels>, radius: f32, window: &mut Window) {
    let radius = px(radius);
    let line = px(THICKNESS);
    let diagonal = Diagonal {
        origin: bounds.origin,
        length: bounds.size.width + bounds.size.height,
    };
    let wide = bounds.size.width - radius * 2.;
    let high = bounds.size.height - radius * 2.;
    for top in [bounds.top(), bounds.bottom() - line] {
        let edge = Bounds::new(point(bounds.left() + radius, top), size(wide, line));
        paint_edge(edge, Along::Width, &diagonal, window);
    }
    for left in [bounds.left(), bounds.right() - line] {
        let edge = Bounds::new(point(left, bounds.top() + radius), size(line, high));
        paint_edge(edge, Along::Height, &diagonal, window);
    }
    let inner = bounds.inset(radius);
    for (center, start) in [
        (inner.origin, 180.),
        (inner.top_right(), 270.),
        (inner.bottom_right(), 0.),
        (inner.bottom_left(), 90.),
    ] {
        paint_corner(center, radius - line / 2., start, &diagonal, window);
    }
}

#[derive(Clone, Copy)]
enum Along {
    Width,
    Height,
}

fn paint_edge(edge: Bounds<Pixels>, along: Along, diagonal: &Diagonal, window: &mut Window) {
    let from = diagonal.share(edge.origin);
    let to = diagonal.share(match along {
        Along::Width => edge.top_right(),
        Along::Height => edge.bottom_left(),
    });
    let inside = STOPS
        .iter()
        .map(|(stop, _)| *stop)
        .filter(|stop| *stop > from && *stop < to);
    let cuts: Vec<f32> = [from].into_iter().chain(inside).chain([to]).collect();
    for pair in cuts.windows(2) {
        let [first, last] = [pair[0], pair[1]];
        let part = |share: f32| (share - from) / (to - from);
        let mut piece = edge;
        let angle = match along {
            Along::Width => {
                piece.origin.x += edge.size.width * part(first);
                piece.size.width = edge.size.width * (part(last) - part(first));
                90.
            }
            Along::Height => {
                piece.origin.y += edge.size.height * part(first);
                piece.size.height = edge.size.height * (part(last) - part(first));
                180.
            }
        };
        let color = linear_gradient(
            angle,
            linear_color_stop(at(first), 0.),
            linear_color_stop(at(last), 1.),
        );
        window.paint_quad(fill(piece, color));
    }
}

fn paint_corner(
    center: Point<Pixels>,
    radius: Pixels,
    start_degrees: f32,
    diagonal: &Diagonal,
    window: &mut Window,
) {
    let on_circle = |piece: u8| {
        let degrees = start_degrees + 90. * f32::from(piece) / f32::from(PIECES_OF_A_CORNER);
        let (sine, cosine) = degrees.to_radians().sin_cos();
        point(center.x + radius * cosine, center.y + radius * sine)
    };
    for piece in 0..PIECES_OF_A_CORNER {
        let (from, to) = (on_circle(piece), on_circle(piece + 1));
        let mut arc = PathBuilder::stroke(px(THICKNESS));
        arc.move_to(from);
        arc.arc_to(point(radius, radius), px(0.), false, true, to);
        if let Ok(arc) = arc.build() {
            window.paint_path(arc, at(diagonal.share(from)));
        }
    }
}
