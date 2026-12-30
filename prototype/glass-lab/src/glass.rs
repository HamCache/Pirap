use std::ptr::NonNull;

use anyhow::{Context as _, Result};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BoxShadow, NativeView, PathBuilder, Window, WindowBackgroundAppearance,
    canvas, div, linear_color_stop, linear_gradient, point, px, relative,
};
use objc2::{MainThreadMarker, available};
use objc2_app_kit::{NSGlassEffectView, NSGlassEffectViewStyle};

use crate::tokens::{Scheme, Tokens, alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    Blur,
    Liquid,
}

impl Material {
    pub fn window_background(self) -> WindowBackgroundAppearance {
        match self {
            Self::Blur => WindowBackgroundAppearance::Blurred,
            Self::Liquid => WindowBackgroundAppearance::Transparent,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Blur => "Window blur",
            Self::Liquid => "Liquid Glass",
        }
    }
}

pub fn liquid_glass(window: &mut Window, cx: &mut App) -> Result<NativeView> {
    let main_thread = MainThreadMarker::new().context("AppKit views need the main thread")?;
    anyhow::ensure!(available!(macos = 26.0), "Liquid Glass needs macOS 26");
    let glass = NSGlassEffectView::new(main_thread);
    glass.setStyle(NSGlassEffectViewStyle::Regular);
    glass.setCornerRadius(0.);
    // SAFETY: `glass` is a live NSView that no other view hierarchy holds.
    unsafe { NativeView::new(NonNull::from(&*glass).cast(), window, cx) }
}

struct Glow {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    color: u32,
    opacity: f32,
}

const DARK_GLOWS: [Glow; 4] = [
    Glow {
        left: -0.06,
        top: -0.02,
        width: 0.26,
        height: 0.24,
        color: 0x1f8fff,
        opacity: 0.42,
    },
    Glow {
        left: 0.08,
        top: 0.44,
        width: 0.24,
        height: 0.28,
        color: 0x0d2c96,
        opacity: 0.6,
    },
    Glow {
        left: -0.08,
        top: 0.92,
        width: 0.3,
        height: 0.16,
        color: 0x5a35d8,
        opacity: 0.45,
    },
    Glow {
        left: 0.48,
        top: -0.12,
        width: 0.26,
        height: 0.14,
        color: 0x0f9cc8,
        opacity: 0.5,
    },
];

const LIGHT_GLOWS: [Glow; 3] = [
    Glow {
        left: -0.06,
        top: 0.04,
        width: 0.3,
        height: 0.34,
        color: 0x8cc6f7,
        opacity: 0.42,
    },
    Glow {
        left: 0.04,
        top: 0.78,
        width: 0.3,
        height: 0.3,
        color: 0xa9b6f0,
        opacity: 0.45,
    },
    Glow {
        left: 0.62,
        top: -0.14,
        width: 0.34,
        height: 0.16,
        color: 0xa9bfd4,
        opacity: 0.4,
    },
];

fn glow(spec: &Glow) -> AnyElement {
    div()
        .absolute()
        .left(relative(spec.left))
        .top(relative(spec.top))
        .w(relative(spec.width))
        .h(relative(spec.height))
        .rounded_full()
        .shadow(vec![
            BoxShadow::new(
                px(0.),
                px(0.),
                alpha(gpui_kit::rgb(spec.color), spec.opacity),
            )
            .blur_radius(px(90.)),
        ])
        .into_any_element()
}

pub fn tint(scheme: Scheme) -> AnyElement {
    let glows: &[Glow] = match scheme {
        Scheme::Light => &LIGHT_GLOWS,
        Scheme::Dark => &DARK_GLOWS,
    };
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(scheme.tokens().glass)
        .children(glows.iter().map(glow))
        .into_any_element()
}

pub fn panel_glow(scheme: Scheme) -> Option<AnyElement> {
    match scheme {
        Scheme::Light => None,
        Scheme::Dark => Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(glow(&Glow {
                    left: 0.62,
                    top: -0.16,
                    width: 0.42,
                    height: 0.26,
                    color: 0x1c60d6,
                    opacity: 0.2,
                }))
                .child(glow(&Glow {
                    left: 0.76,
                    top: 0.86,
                    width: 0.36,
                    height: 0.26,
                    color: 0x5e3cdc,
                    opacity: 0.15,
                }))
                .into_any_element(),
        ),
    }
}

pub fn rim(tokens: &Tokens, radius: f32) -> impl IntoElement {
    let (from, to) = tokens.rim;
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let edge = bounds.inset(px(0.5));
            let radius = px(radius);
            let radii = point(radius, radius);
            let (left, right) = (edge.left(), edge.right());
            let (top, bottom) = (edge.top(), edge.bottom());
            let mut path = PathBuilder::stroke(px(1.));
            path.move_to(point(left + radius, top));
            path.line_to(point(right - radius, top));
            path.arc_to(radii, px(0.), false, true, point(right, top + radius));
            path.line_to(point(right, bottom - radius));
            path.arc_to(radii, px(0.), false, true, point(right - radius, bottom));
            path.line_to(point(left + radius, bottom));
            path.arc_to(radii, px(0.), false, true, point(left, bottom - radius));
            path.line_to(point(left, top + radius));
            path.arc_to(radii, px(0.), false, true, point(left + radius, top));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(
                    path,
                    linear_gradient(135., linear_color_stop(from, 0.), linear_color_stop(to, 1.)),
                );
            }
        },
    )
    .absolute()
    .inset_0()
}
