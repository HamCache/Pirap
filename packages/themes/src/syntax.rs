use std::sync::{Arc, LazyLock, Once};

use gpui_kit::Rgba;
use gpui_kit::component::highlighter::{HighlightTheme, LanguageRegistry};
use serde_json::{Value, json};

use crate::{Scheme, Tokens};

static LIGHT: LazyLock<Option<Arc<HighlightTheme>>> = LazyLock::new(|| build(Scheme::Light));
static DARK: LazyLock<Option<Arc<HighlightTheme>>> = LazyLock::new(|| build(Scheme::Dark));

static LANGUAGES: Once = Once::new();

const GRAPHQL: &str = r#"
(comment) @comment
(operation_type) @keyword
["fragment" "on" "type" "input" "interface" "enum" "union" "scalar" "schema" "directive" "extend" "implements" "repeatable"] @keyword
(string_value) @string
(int_value) @number
(float_value) @number
(boolean_value) @boolean
(null_value) @boolean
(directive "@" @attribute)
(directive (name) @attribute)
"#;

fn colour_what_the_kit_leaves_plain() {
    let languages = LanguageRegistry::singleton();
    if let Some(mut json) = languages.language("json") {
        json.highlights = json.highlights.replace("@property", "@label").into();
        languages.register("json", &json);
    }
    if let Some(mut graphql) = languages.language("graphql") {
        graphql.highlights = GRAPHQL.into();
        languages.register("graphql", &graphql);
    }
}

pub(crate) fn syntax(scheme: Scheme) -> Option<Arc<HighlightTheme>> {
    LANGUAGES.call_once(colour_what_the_kit_leaves_plain);
    match scheme {
        Scheme::Light => LIGHT.clone(),
        Scheme::Dark => DARK.clone(),
    }
}

fn hex(color: Rgba) -> String {
    let byte = |part: f32| (part * 255.).round() as u8;
    let (r, g, b, a) = (byte(color.r), byte(color.g), byte(color.b), byte(color.a));
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

fn colours(tokens: &Tokens) -> Value {
    let ink = |color: Rgba| json!({ "color": hex(color) });
    json!({
        "attribute": ink(tokens.violet),
        "boolean": ink(tokens.violet),
        "comment": ink(tokens.muted),
        "comment_doc": ink(tokens.muted),
        "constant": ink(tokens.violet),
        "constructor": ink(tokens.accent),
        "embedded": ink(tokens.ink),
        "function": ink(tokens.accent),
        "keyword": ink(tokens.violet),
        "label": ink(tokens.violet),
        "link_text": ink(tokens.accent),
        "link_uri": ink(tokens.accent),
        "number": ink(tokens.amber),
        "operator": ink(tokens.ink),
        "property": ink(tokens.ink),
        "punctuation": ink(tokens.ink),
        "punctuation.bracket": ink(tokens.ink),
        "punctuation.delimiter": ink(tokens.ink),
        "punctuation.list_marker": ink(tokens.accent),
        "punctuation.special": ink(tokens.accent),
        "string": ink(tokens.green),
        "string.escape": ink(tokens.amber),
        "string.regex": ink(tokens.amber),
        "string.special": ink(tokens.amber),
        "tag": ink(tokens.accent),
        "tag.doctype": ink(tokens.muted),
        "text.literal": ink(tokens.green),
        "title": { "color": hex(tokens.ink), "font_weight": 700 },
        "type": ink(tokens.amber),
        "variable": ink(tokens.ink),
        "variable.special": ink(tokens.violet),
    })
}

fn build(scheme: Scheme) -> Option<Arc<HighlightTheme>> {
    let tokens = scheme.tokens();
    let theme = json!({
        "name": "Pirap",
        "appearance": match scheme { Scheme::Light => "light", Scheme::Dark => "dark" },
        "style": {
            "editor.background": "#00000000",
            "editor.foreground": hex(tokens.ink),
            "editor.gutter.background": "#00000000",
            "editor.active_line.background": "#00000000",
            "editor.line_number": hex(tokens.muted),
            "editor.active_line_number": hex(tokens.ink),
            "error": hex(tokens.red),
            "error.background": hex(tokens.popover),
            "error.border": hex(tokens.red_edge),
            "syntax": colours(tokens),
        }
    });
    serde_json::from_value(theme).ok().map(Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_has_the_colours_of_both_themes() {
        for scheme in [Scheme::Light, Scheme::Dark] {
            let theme = syntax(scheme).expect("the theme fits gpui-kit");
            let string = theme.style("string").and_then(|style| style.color);
            let wanted = gpui_kit::Hsla::from(scheme.tokens().green);
            let found = string.expect("a string has a colour");
            assert!((found.h - wanted.h).abs() < 0.01, "{scheme:?}");
            assert!((found.l - wanted.l).abs() < 0.01, "{scheme:?}");
        }
    }
}
