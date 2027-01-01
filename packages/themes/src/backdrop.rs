use std::sync::{Arc, LazyLock};

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Corners, RenderImage, Rgba, canvas, px};
use image::{Frame, RgbaImage};

use super::Scheme;

pub const BACKDROP_OPACITY: f32 = 0.9;

type Color = [f32; 3];

struct Glow {
    center: (f32, f32),
    radius: (f32, f32),
    color: u32,
    opacity: f32,
}

const fn glow(radius: (f32, f32), center: (f32, f32), color: u32, opacity: f32) -> Glow {
    Glow {
        center,
        radius,
        color,
        opacity,
    }
}

struct Painting {
    base: u32,
    top_first: &'static [Glow],
    saturation: f32,
}

const LIGHT_WINDOW: Painting = Painting {
    base: 0xc4d0db,
    top_first: &[
        glow((0.7, 0.6), (0.08, 0.2), 0x8cc6f7, 1.),
        glow((0.6, 0.7), (0.22, 0.95), 0xa9b6f0, 1.),
        glow((0.6, 0.6), (0.8, 0.), 0xa9bfd4, 1.),
    ],
    saturation: 1.5,
};

const DARK_WINDOW: Painting = Painting {
    base: 0x040814,
    top_first: &[
        glow((0.46, 0.42), (0.04, 0.12), 0x1f8fff, 1.),
        glow((0.42, 0.46), (0.3, 0.62), 0x0d2c96, 1.),
        glow((0.5, 0.4), (0.06, 1.04), 0x5a35d8, 1.),
        glow((0.4, 0.3), (0.62, -0.06), 0x0f9cc8, 1.),
    ],
    saturation: 1.15,
};

const DARK_PANEL: Painting = Painting {
    base: 0x080c13,
    top_first: &[
        glow((0.7, 0.46), (0.86, 0.), 0x1c60d6, 0.24),
        glow((0.6, 0.5), (1., 1.), 0x5e3cdc, 0.17),
    ],
    saturation: 1.,
};

fn color(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    [r, g, b].map(|channel| f32::from(channel) / 255.)
}

fn over(below: Color, above: Color, opacity: f32) -> Color {
    std::array::from_fn(|channel| below[channel] * (1. - opacity) + above[channel] * opacity)
}

fn saturated(color: Color, amount: f32) -> Color {
    let [r, g, b] = color;
    let grey = 0.213 * r + 0.715 * g + 0.072 * b;
    color.map(|channel| (grey + (channel - grey) * amount).clamp(0., 1.))
}

impl Painting {
    fn at(&self, x: f32, y: f32) -> Color {
        let painted = self
            .top_first
            .iter()
            .rev()
            .fold(color(self.base), |below, glow| {
                let across = (x - glow.center.0) / glow.radius.0;
                let down = (y - glow.center.1) / glow.radius.1;
                let share = (1. - across.hypot(down)).max(0.);
                over(below, color(glow.color), share * glow.opacity)
            });
        saturated(painted, self.saturation)
    }
}

fn picture(width: u16, height: u16, paint: impl Fn(f32, f32) -> (Color, f32)) -> Arc<RenderImage> {
    let pixels = RgbaImage::from_fn(width.into(), height.into(), |x, y| {
        let share = |index: u32, count: u16| (index as f32 + 0.5) / f32::from(count);
        let (color, opacity) = paint(share(x, width), share(y, height));
        let [r, g, b] = color.map(byte);
        image::Rgba([b, g, r, byte(opacity)])
    });
    Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}

fn byte(channel: f32) -> u8 {
    (channel.clamp(0., 1.) * 255.).round() as u8
}

pub fn window_color(scheme: Scheme, x: f32, y: f32) -> Color {
    let painting = match scheme {
        Scheme::Light => &LIGHT_WINDOW,
        Scheme::Dark => &DARK_WINDOW,
    };
    let Rgba { r, g, b, a } = scheme.tokens().glass;
    over(painting.at(x, y), [r, g, b], a)
}

pub fn window_fill(scheme: Scheme) -> Arc<RenderImage> {
    static LIGHT: LazyLock<Arc<RenderImage>> = LazyLock::new(|| window_picture(Scheme::Light));
    static DARK: LazyLock<Arc<RenderImage>> = LazyLock::new(|| window_picture(Scheme::Dark));
    match scheme {
        Scheme::Light => LIGHT.clone(),
        Scheme::Dark => DARK.clone(),
    }
}

fn window_picture(scheme: Scheme) -> Arc<RenderImage> {
    picture(320, 200, |x, y| {
        (window_color(scheme, x, y), BACKDROP_OPACITY)
    })
}

pub fn panel_fill(scheme: Scheme) -> Option<Arc<RenderImage>> {
    static DARK: LazyLock<Arc<RenderImage>> =
        LazyLock::new(|| picture(240, 180, |x, y| (DARK_PANEL.at(x, y), 1.)));
    match scheme {
        Scheme::Light => None,
        Scheme::Dark => Some(DARK.clone()),
    }
}

pub fn gradient_fill(scheme: Scheme) -> Option<Arc<RenderImage>> {
    const WIDTH: f32 = 100.;
    const HEIGHT: f32 = 32.;
    const STOPS: [(f32, u32); 3] = [(0., 0x9adfff), (0.55, 0x6aaeff), (1., 0x8d9bff)];
    static DARK: LazyLock<Arc<RenderImage>> = LazyLock::new(|| {
        picture(100, 32, |x, y| {
            let along = (x * WIDTH + y * HEIGHT) / (WIDTH + HEIGHT);
            (between(&STOPS, along), 1.)
        })
    });
    match scheme {
        Scheme::Light => None,
        Scheme::Dark => Some(DARK.clone()),
    }
}

pub fn painted(picture: Arc<RenderImage>, radius: f32, outside: f32) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let corners = Corners::all(px(radius));
            let _ = window.paint_image(bounds, bounds, corners, picture, 0, false);
        },
    )
    .absolute()
    .top(px(-outside))
    .left(px(-outside))
    .right(px(-outside))
    .bottom(px(-outside))
    .into_any_element()
}

pub fn between(stops: &[(f32, u32)], along: f32) -> Color {
    let next = stops
        .iter()
        .position(|(at, _)| *at >= along)
        .unwrap_or(stops.len() - 1)
        .max(1);
    let ((from, first), (to, second)) = (stops[next - 1], stops[next]);
    let share = ((along - from) / (to - from)).clamp(0., 1.);
    over(color(first), color(second), share)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(color: Color) -> String {
        color
            .map(|channel| format!("{:02x}", byte(channel)))
            .concat()
    }

    #[test]
    fn the_glass_has_the_colours_of_the_drafts() {
        let drawn = [
            (Scheme::Dark, 0.0078, 0.2875, 0x072444),
            (Scheme::Dark, 0.0703, 0.6625, 0x060e2a),
            (Scheme::Dark, 0.125, 0.4125, 0x061836),
            (Scheme::Dark, 0.2031, 0.7875, 0x091037),
            (Scheme::Dark, 0.0469, 0.9875, 0x1d144c),
            (Scheme::Dark, 0.5469, 0.0125, 0x032a3a),
            (Scheme::Light, 0.0078, 0.2875, 0xd6edfc),
            (Scheme::Light, 0.0703, 0.6625, 0xdfebfc),
            (Scheme::Light, 0.2031, 0.7875, 0xe1e8fc),
            (Scheme::Light, 0.5469, 0.0125, 0xdeecf8),
        ];
        for (scheme, x, y, wanted) in drawn {
            assert_close(window_color(scheme, x, y), wanted);
        }
        assert_close(DARK_PANEL.at(0.7698, 0.0107), 0x0c1d3c);
        assert_close(DARK_PANEL.at(0.99, 0.986), 0x161434);
    }

    fn assert_close(found: Color, wanted: u32) {
        let distance = found
            .iter()
            .zip(color(wanted))
            .map(|(left, right)| (left - right).abs() * 255.)
            .fold(0., f32::max);
        assert!(distance <= 6., "{} is not {wanted:06x}", hex(found));
    }

    #[test]
    fn a_gradient_passes_every_stop() {
        let stops = [(0., 0x000000), (0.5, 0xff0000), (1., 0x0000ff)];
        assert_eq!(hex(between(&stops, 0.)), "000000");
        assert_eq!(hex(between(&stops, 0.5)), "ff0000");
        assert_eq!(hex(between(&stops, 1.)), "0000ff");
        assert_eq!(hex(between(&stops, 0.25)), "800000");
    }
}
