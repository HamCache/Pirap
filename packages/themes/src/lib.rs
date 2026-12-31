#![forbid(unsafe_code)]

mod backdrop;
mod rim;
mod syntax;
mod tokens;

use std::sync::Arc;

use gpui_kit::component::{Theme as KitTheme, ThemeMode};
use gpui_kit::{
    App, Font, FontFallbacks, Global, Hsla, RenderImage, Rgba, SharedString, WindowAppearance,
    font, px,
};
use pirap_domain::Theme;

pub use backdrop::{BACKDROP_OPACITY, gradient_fill, painted, panel_fill, window_fill};
pub use rim::rim;
pub use tokens::Tokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

impl Scheme {
    pub fn of(theme: Theme, system: WindowAppearance) -> Self {
        match (theme, system) {
            (Theme::Light, _)
            | (Theme::System, WindowAppearance::Light | WindowAppearance::VibrantLight) => {
                Self::Light
            }
            (Theme::Dark, _)
            | (Theme::System, WindowAppearance::Dark | WindowAppearance::VibrantDark) => Self::Dark,
        }
    }

    pub fn other(self) -> Theme {
        match self {
            Self::Light => Theme::Dark,
            Self::Dark => Theme::Light,
        }
    }

    pub fn tokens(self) -> &'static Tokens {
        match self {
            Self::Light => &tokens::LIGHT,
            Self::Dark => &tokens::DARK,
        }
    }

    fn mode(self) -> ThemeMode {
        match self {
            Self::Light => ThemeMode::Light,
            Self::Dark => ThemeMode::Dark,
        }
    }

    fn appearance(self) -> WindowAppearance {
        match self {
            Self::Light => WindowAppearance::Light,
            Self::Dark => WindowAppearance::Dark,
        }
    }
}

pub struct Look {
    pub scheme: Scheme,
    pub tokens: &'static Tokens,
    pub window: Arc<RenderImage>,
    pub panel: Option<Arc<RenderImage>>,
    pub primary: Option<Arc<RenderImage>>,
}

impl Global for Look {}

pub fn look(cx: &App) -> &Look {
    cx.global::<Look>()
}

pub fn tokens(cx: &App) -> &'static Tokens {
    look(cx).tokens
}

pub const TEXT_SIZE: f32 = 13.;
pub const LINE_HEIGHT: f32 = 1.5;
const TEXT_FAMILY: &str = ".SystemUIFont";
pub const CODE_FAMILY: &str = "Menlo";
const THAI_FAMILY: &str = "Sukhumvit Set";

pub fn text_font() -> Font {
    with_thai(font(TEXT_FAMILY))
}

pub fn code_font() -> Font {
    with_thai(font(CODE_FAMILY))
}

fn with_thai(mut font: Font) -> Font {
    font.fallbacks = Some(FontFallbacks::from_fonts(vec![THAI_FAMILY.to_owned()]));
    font
}

pub fn wear(scheme: Scheme, theme: Theme, cx: &mut App) {
    let tokens = scheme.tokens();
    cx.set_window_appearance(match theme {
        Theme::System => None,
        Theme::Light | Theme::Dark => Some(scheme.appearance()),
    });
    KitTheme::change(scheme.mode(), None, cx);
    KitTheme::update(cx, |kit| {
        kit.font_family = SharedString::new_static(TEXT_FAMILY);
        kit.mono_font_family = SharedString::new_static(CODE_FAMILY);
        kit.font_size = px(TEXT_SIZE);
        kit.mono_font_size = px(TEXT_SIZE);
        kit.radius = px(9.);
        let colors = &mut kit.colors;
        colors.background = tokens.panel.into();
        colors.foreground = tokens.ink.into();
        colors.muted_foreground = tokens.muted.into();
        colors.border = tokens.line.into();
        colors.input = tokens.line.into();
        colors.popover = tokens.popover.into();
        colors.popover_foreground = tokens.ink.into();
        colors.accent = tokens.tint.into();
        colors.accent_foreground = tokens.ink.into();
        colors.caret = tokens.accent.into();
        colors.ring = tokens.accent.into();
        colors.primary = tokens.accent.into();
        colors.primary_foreground = tokens.on_accent.into();
        colors.selection = faded(tokens.accent, 0.28);
        if let Some(theme) = syntax::syntax(scheme) {
            kit.highlight_theme = theme;
        }
    });
    cx.set_global(Look {
        scheme,
        tokens,
        window: window_fill(scheme),
        panel: panel_fill(scheme),
        primary: gradient_fill(scheme),
    });
    cx.refresh_windows();
}

pub fn faded(color: Rgba, opacity: f32) -> Hsla {
    Hsla::from(color).opacity(opacity)
}
