use std::sync::Arc;

use gpui_kit::component::{Theme, ThemeMode, highlighter::HighlightTheme};
use gpui_kit::{App, Hsla, Rgba, SharedString, px, rgb, rgba};
use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub ink: Rgba,
    pub muted: Rgba,
    pub line: Rgba,
    pub panel: Rgba,
    pub sunk: Rgba,
    pub glass: Rgba,
    pub accent: Rgba,
    pub on_accent: Rgba,
    pub tint: Rgba,
    pub violet: Rgba,
    pub amber: Rgba,
    pub amber_bg: Rgba,
    pub red: Rgba,
    pub green: Rgba,
    pub popover: Rgba,
    pub control: Rgba,
    pub selected: (Rgba, Rgba),
    pub primary: (Rgba, Rgba),
    pub rim: (Rgba, Rgba),
}

impl Scheme {
    pub fn toggled(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    pub fn tokens(self) -> Tokens {
        match self {
            Self::Light => Tokens {
                ink: rgb(0x1b2430),
                muted: rgb(0x526072),
                line: rgb(0xd3dae2),
                panel: rgb(0xffffff),
                sunk: rgb(0xf3f6f8),
                glass: rgba(0xf6f9fb80),
                accent: rgb(0x0b5fd0),
                on_accent: rgb(0xffffff),
                tint: rgb(0xdceafd),
                violet: rgb(0x6a3fa0),
                amber: rgb(0x855000),
                amber_bg: rgb(0xfdf1dc),
                red: rgb(0xb3261e),
                green: rgb(0x19703a),
                popover: rgb(0xffffff),
                control: rgba(0xffffff99),
                selected: (rgba(0xffffffeb), rgba(0xffffffeb)),
                primary: (rgb(0x0b5fd0), rgb(0x0b5fd0)),
                rim: (rgba(0xffffffe6), rgba(0xffffff66)),
            },
            Self::Dark => Tokens {
                ink: rgb(0xeaf1fb),
                muted: rgb(0x93a4bb),
                line: rgb(0x1a2535),
                panel: rgb(0x080c13),
                sunk: rgb(0x05080e),
                glass: rgba(0x04070ea8),
                accent: rgb(0x74b8ff),
                on_accent: rgb(0x06264d),
                tint: rgb(0x0f2747),
                violet: rgb(0xc3a7f2),
                amber: rgb(0xf0b660),
                amber_bg: rgb(0x261b0a),
                red: rgb(0xff9189),
                green: rgb(0x74d694),
                popover: rgb(0x0b111c),
                control: rgba(0x78a5e61f),
                selected: (rgba(0x4aa0ff5c), rgba(0x6e5aff29)),
                primary: (rgb(0x9adfff), rgb(0x7f9fff)),
                rim: (rgb(0x6cc4ff), rgb(0x6a4df0)),
            },
        }
    }

    fn mode(self) -> ThemeMode {
        match self {
            Self::Light => ThemeMode::Light,
            Self::Dark => ThemeMode::Dark,
        }
    }
}

pub const MONO: &str = "Menlo";

pub fn apply(scheme: Scheme, cx: &mut App) {
    let tokens = scheme.tokens();
    let highlight = highlight_theme(scheme);
    Theme::change(scheme.mode(), None, cx);
    Theme::update(cx, |theme| {
        theme.mono_font_family = SharedString::from(MONO);
        theme.mono_font_size = px(13.);
        theme.font_size = px(13.);
        if let Some(highlight) = highlight {
            theme.highlight_theme = Arc::new(highlight);
        }
        let colors = &mut theme.colors;
        colors.background = tokens.sunk.into();
        colors.foreground = tokens.ink.into();
        colors.muted_foreground = tokens.muted.into();
        colors.border = tokens.line.into();
        colors.popover = tokens.popover.into();
        colors.popover_foreground = tokens.ink.into();
        colors.accent = tokens.tint.into();
        colors.accent_foreground = tokens.ink.into();
        colors.caret = tokens.accent.into();
        colors.ring = tokens.accent.into();
        colors.primary = tokens.accent.into();
        colors.primary_foreground = tokens.on_accent.into();
        colors.blue = tokens.accent.into();
        colors.selection = alpha(tokens.accent, 0.28);
    });
}

pub fn alpha(color: Rgba, alpha: f32) -> Hsla {
    Hsla::from(color).opacity(alpha)
}

fn hex(color: Rgba) -> String {
    let byte = |channel: f32| (channel * 255.).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(color.r),
        byte(color.g),
        byte(color.b)
    )
}

fn highlight_theme(scheme: Scheme) -> Option<HighlightTheme> {
    let tokens = scheme.tokens();
    let color = |color: Rgba| json!({ "color": hex(color) });
    serde_json::from_value(json!({
        "name": "Pirap",
        "appearance": match scheme { Scheme::Light => "light", Scheme::Dark => "dark" },
        "style": {
            "editor.background": hex(tokens.sunk),
            "editor.foreground": hex(tokens.ink),
            "editor.line_number": hex(tokens.muted),
            "editor.active_line_number": hex(tokens.ink),
            "syntax": {
                "keyword": color(tokens.violet),
                "function": color(tokens.accent),
                "string": color(tokens.green),
                "number": color(tokens.amber),
                "comment": color(tokens.muted),
                "property": color(tokens.ink),
                "variable": color(tokens.ink)
            }
        }
    }))
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlight_theme_parses_in_both_schemes() {
        for scheme in [Scheme::Light, Scheme::Dark] {
            let theme = highlight_theme(scheme).expect("the theme JSON matches gpui-kit");
            assert!(theme.style.syntax.keyword.is_some());
            assert!(theme.style.editor_background.is_some());
        }
    }
}
