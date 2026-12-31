use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyView, App, Context, Entity, FontWeight, HeadlessAppContext, Window, div, px, size,
};
use pirap_components::{
    KeyValue, KeyValueColumns, KeyValues, KnownNames, RowValue, Split, SplitPanes, SplitShares,
    VariableField, VariableText, text_switch,
};
use pirap_domain::{LanguageCode, Theme, VarName};
use pirap_icons::Assets;
use pirap_text::{Language, speak};
use pirap_themes::{Scheme, TEXT_SIZE, text_font, tokens, wear};

const STATES: [&str; 6] = [
    "params",
    "params-text",
    "form",
    "vars",
    "variables",
    "split",
];

fn known() -> KnownNames {
    let names = ["base_url", "order_id", "api_token"];
    names
        .iter()
        .filter_map(|name| VarName::parse(name).ok())
        .collect()
}

fn row(is_on: bool, key: &str, value: &str, description: &str) -> KeyValue {
    KeyValue {
        is_on,
        description: description.to_owned(),
        ..KeyValue::new(key, value)
    }
}

struct Tables {
    tables: Vec<Entity<KeyValues>>,
}

impl Tables {
    fn new(state: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let columns = match state {
            "form" => KeyValueColumns::Form,
            "vars" => KeyValueColumns::KeyAndValue,
            _ => KeyValueColumns::WithDescription,
        };
        let rows = match state {
            "form" => vec![
                row(true, "note", "ห่อของขวัญ", ""),
                KeyValue {
                    value: RowValue::Attached(None),
                    content_type: "application/pdf".to_owned(),
                    ..row(true, "receipt", "", "PDF ไม่เกิน 5 MB")
                },
                KeyValue {
                    value: RowValue::Attached(Some(
                        "files/a-long-name-of-a-receipt.pdf".to_owned(),
                    )),
                    ..row(false, "receipt", "", "")
                },
            ],
            "vars" => vec![
                row(true, "base_url", "http://localhost:3000", ""),
                row(true, "tenant_id", "shop-7", ""),
            ],
            _ => vec![
                row(true, "notify", "true", "ส่งอีเมลหลังสร้าง"),
                row(false, "dry_run", "{{base_url}}", "ทดลองโดยไม่บันทึก"),
                row(true, "after", "{{order_id}}", "เริ่มหลังรายการนี้"),
                row(true, "api_key", "{{shop}}/{{order_id}}", ""),
            ],
        };
        let table = cx.new(|_| KeyValues::new("rows", "Query params", columns, rows));
        table.update(cx, |table, cx| {
            table.set_names(&known(), cx);
            if state == "params-text" {
                table.show_as_text(true, window, cx);
            }
        });
        Self {
            tables: vec![table],
        }
    }
}

impl Render for Tables {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .children(self.tables.iter().map(|table| {
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .px(px(16.))
                            .py(px(12.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Query params"),
                            )
                            .children(text_switch(table, cx)),
                    )
                    .child(table.clone())
            }))
    }
}

struct Fields {
    texts: Vec<Entity<VariableText>>,
}

impl Fields {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let texts = [
            "{{base_url}}/orders?after={{order_id}}",
            "{{base_url}}/{{shop}}/ผู้ใช้/{{ร้าน}}",
            "",
        ];
        Self {
            texts: texts
                .iter()
                .map(|text| cx.new(|cx| VariableText::new(*text, window, cx)))
                .collect(),
        }
    }
}

impl Render for Fields {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let fields = self.texts.iter().enumerate();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .children(fields.map(|(index, text)| {
                let field = VariableField::new(format!("field-{index}"), "URL", text);
                field
                    .hint("วาง URL หรือ cURL")
                    .names(&known())
                    .text_size(14.)
            }))
    }
}

struct Panes {
    split: Entity<Split>,
    first: Entity<Tables>,
    second: Entity<Fields>,
}

impl Render for Panes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        SplitPanes::new(
            "panes",
            "Request and answer",
            &self.split,
            self.first.clone(),
            self.second.clone(),
        )
        .stacked_under(760.)
    }
}

struct Page {
    content: AnyView,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx);
        div()
            .size_full()
            .bg(tokens.panel)
            .text_color(tokens.ink)
            .font(text_font())
            .text_size(px(TEXT_SIZE))
            .child(self.content.clone())
    }
}

fn content(state: &str, window: &mut Window, cx: &mut App) -> AnyView {
    match state {
        "variables" => cx.new(|cx| Fields::new(window, cx)).into(),
        "split" => cx
            .new(|cx| Panes {
                split: cx.new(|cx| Split::new(SplitShares::default(), cx)),
                first: cx.new(|cx| Tables::new("params", window, cx)),
                second: cx.new(|cx| Fields::new(window, cx)),
            })
            .into(),
        _ => cx.new(|cx| Tables::new(state, window, cx)).into(),
    }
}

fn picture(
    state: &str,
    scheme: Scheme,
    language: &str,
    (width, height): (f32, f32),
) -> Result<image::RgbaImage, String> {
    let platform = gpui_kit::platform::current_platform(true);
    let mut cx = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    let code = LanguageCode::parse(language).map_err(|error| error.to_string())?;
    let theme = match scheme {
        Scheme::Light => Theme::Light,
        Scheme::Dark => Theme::Dark,
    };
    cx.update(|cx| {
        gpui_kit::init(cx);
        wear(scheme, theme, cx);
        speak(Language::of(&code), cx);
    });
    let window = cx
        .open_window(size(px(width), px(height)), |window, cx| {
            let content = content(state, window, cx);
            let page = cx.new(|_| Page { content });
            cx.new(|cx| Root::new(page, window, cx))
        })
        .map_err(|error| error.to_string())?;
    for _ in 0..4 {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .map_err(|error| error.to_string())?;
    }
    cx.capture_screenshot(window.into())
        .map_err(|error| error.to_string())
}

fn main() -> Result<(), String> {
    let mut arguments = std::env::args().skip(1);
    let folder = PathBuf::from(arguments.next().unwrap_or("target/gallery".to_owned()));
    let wanted = arguments.next().unwrap_or("all".to_owned());
    let width: f32 = arguments
        .next()
        .and_then(|width| width.parse().ok())
        .unwrap_or(500.);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let is_wanted = |state: &&str| wanted == "all" || wanted.split(',').any(|one| one == *state);
    for state in STATES.into_iter().filter(is_wanted) {
        for (scheme, name, language) in
            [(Scheme::Light, "light", "en"), (Scheme::Dark, "dark", "th")]
        {
            let file = folder.join(format!("{state}-{name}-{width}.png"));
            picture(state, scheme, language, (width, 420.))?
                .save(&file)
                .map_err(|error| error.to_string())?;
            println!("{}", file.display());
        }
    }
    Ok(())
}
