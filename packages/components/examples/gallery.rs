use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyView, App, Context, Entity, FontWeight, HeadlessAppContext, KeyUpEvent, Keystroke,
    PlatformInput, Subscription, Window, div, px, size,
};
use pirap_components::{
    CardContent, CardEvent, CardHolder, CardInUse, CardOutcome, CardQuestion, CardSlot,
    CardStanding, CardValue, CodeEditor, CodeLanguage, CodeProblem, CodeText, KeyValue,
    KeyValueColumns, KeyValues, KnownNames, MarkdownEditor, MarkdownPanes, MarkdownStatus,
    MarkdownView, NoCollection, RowValue, Split, SplitPanes, SplitShares, VariableCard,
    VariableField, VariableText, text_switch,
};
use pirap_domain::{LanguageCode, Level, SecretValue, Theme, ValueSource, VarName};
use pirap_icons::Assets;
use pirap_text::{Language, speak};
use pirap_themes::{Scheme, TEXT_SIZE, text_font, tokens, wear};

const STATES: [&str; 34] = [
    "params",
    "params-text",
    "form",
    "vars",
    "variables",
    "split",
    "code",
    "code-find",
    "script",
    "xml",
    "graphql",
    "markdown-code",
    "docs",
    "card",
    "card-edit",
    "card-saved",
    "card-secret",
    "card-none",
    "card-script",
    "card-failed",
    "card-global",
    "card-folder",
    "card-draft",
    "card-guess",
    "card-elsewhere",
    "card-alone",
    "card-saving",
    "card-revealed",
    "card-changed",
    "card-lines",
    "editor",
    "editor-split",
    "editor-result",
    "editor-saved",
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

struct Code {
    text: Entity<CodeText>,
    is_read_only: bool,
}

const JSON: &str = r#"{
  "items": [ // what is bought
    { "sku": "SEED-1KG", "qty": 2, "gift": true, "note": null }
  ],
  "address_id": {{order_id}},
  "shop": "{{shop}}",
  "ที่อยู่": "ผู้รับ ๑๒ ถนนสุขุมวิท แขวงคลองเตย เขตคลองเตย กรุงเทพมหานคร 10110",
  "total": oops
}"#;
const SCRIPT: &str = r#"const order = pm.response.json();

pm.test("order created", () => {
  pm.expect(pm.response.code).to.equal(201);
});
// keep the order for the next request
pm.environment.set("order_id", order.id);
pm.variables.set("again", /a+/.test(`x${order.id}`));"#;
const XML: &str = r#"<?xml version="1.0"?>
<!-- an order -->
<order id="{{order_id}}">
  <sku gift="yes">SEED-1KG</sku>
  <qty>2</qty>
</order>"#;
const GRAPHQL: &str = r#"query Order($id: ID!) {
  order(id: $id, tag: "a", limit: 2) @include(if: true) { status total } # one
}
fragment One on Order { id }"#;
const MARKDOWN: &str = r#"# Create order

Sends **one** order to `{{base_url}}`.

- a list
> a quote

```json
{ "a": 1 }
```"#;

impl Code {
    fn new(state: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (language, text) = match state {
            "script" => (CodeLanguage::JavaScript, SCRIPT),
            "xml" => (CodeLanguage::Xml, XML),
            "graphql" => (CodeLanguage::GraphQl, GRAPHQL),
            "markdown-code" => (CodeLanguage::Markdown, MARKDOWN),
            _ => (CodeLanguage::Json, JSON),
        };
        let text = cx.new(|cx| CodeText::new(language, text, window, cx));
        text.update(cx, |text, cx| match state {
            "code" => {
                let problem = CodeProblem::at_columns(8, 12..16, "oops is not a value");
                text.set_problems(vec![problem], cx);
            }
            "code-find" => {
                text.open_find(window, cx);
                text.look_for_text("order", window, cx);
            }
            "script" => text.mark_line(Some(4), cx),
            _ => {}
        });
        Self {
            text,
            is_read_only: state == "code-find",
        }
    }
}

impl Render for Code {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        CodeEditor::new("code", "Body", &self.text)
            .names(&known())
            .read_only(self.is_read_only)
    }
}

struct Docs;

const DOCS: &str = r#"# สร้างออเดอร์

สร้างออเดอร์ใหม่ ต้องมี **`Idempotency-Key`** และดู [คู่มือ](https://docs.test/orders)

## คำตอบ

| รหัส | ความหมาย |
| --- | --- |
| 201 | สร้างแล้ว |
| 409 | `Idempotency-Key` ซ้ำ |

![แผนผังการสั่งซื้อ](https://pictures.test/orders.png)

- [x] dev
- [ ] staging ![ป้าย](https://pictures.test/badge.png) ในบรรทัด

> ของในตะกร้าถูกล้าง

```json
{ "id": 1042, "status": "created" }
```"#;

impl Render for Docs {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .p(px(16.))
            .child(MarkdownView::new("docs", "Docs", DOCS, |_, _, _| {}))
    }
}

const WRITTEN: &str = "# Create order\n\nCreates an order from the cart. ต้อง Login ก่อนส่ง\n\n![Order states](https://images.example.com/order-states.png)\n\n## Answers\n\n| Status | Meaning |\n| --- | --- |\n| `201` | The order is created |\n| `409` | The **Idempotency-Key** repeats |\n\n## Checked on\n\n- [x] dev\n- [ ] staging\n";

fn docs_editor(state: &str, window: &mut Window, cx: &mut App) -> Entity<MarkdownEditor> {
    cx.new(|cx| {
        let mut editor = MarkdownEditor::new("docs", "Docs", WRITTEN, window, cx);
        editor.set_panes(
            match state {
                "editor-split" | "editor-saved" => MarkdownPanes::SideBySide,
                "editor-result" => MarkdownPanes::Result,
                _ => MarkdownPanes::Write,
            },
            cx,
        );
        let is_saved = state == "editor-saved";
        editor.set_status(
            Some(if is_saved {
                MarkdownStatus::Saved
            } else {
                MarkdownStatus::NotSaved
            }),
            cx,
        );
        editor.focus(window, cx);
        editor
    })
}

struct Card {
    state: String,
    url: Entity<VariableText>,
    card: Entity<VariableCard>,
    _hears: [Subscription; 2],
}

fn holder(path: &str, title: &str) -> CardHolder {
    CardHolder {
        document: path.parse().expect("the paths of the gallery are valid"),
        title: title.to_owned().into(),
    }
}

fn slot(holder: CardHolder, value: Option<CardValue>, standing: CardStanding) -> CardSlot {
    CardSlot {
        holder,
        value,
        standing,
        is_in_a_draft: false,
        problem: None,
    }
}

fn plain(text: &str) -> Option<CardValue> {
    Some(CardValue::Plain(text.to_owned().into()))
}

const SECRET: CardValue = CardValue::Secret {
    is_on_this_computer: true,
};

fn used(value: Option<CardValue>, level: Level, holder: CardHolder) -> Option<CardInUse> {
    value.map(|value| CardInUse {
        value,
        level,
        source: ValueSource::Document,
        holder: Some(holder),
    })
}

fn card_name(state: &str) -> &'static str {
    match state {
        "card-secret" | "card-revealed" | "card-lines" => "api_token",
        "card-none" => "coupon_code",
        "card-script" => "order_id",
        "card-folder" => "refund_reason",
        "card-elsewhere" => "refund_pin",
        "card-alone" => "shop_id",
        _ => "base_url",
    }
}

fn card_content(state: &str) -> CardContent {
    use CardStanding::{Empty, InUse, Overridden};
    let orders = || holder("collections/orders/collection.yaml", "Orders");
    let dev = || holder("environments/dev.yaml", "dev");
    let refunds = holder("collections/orders/refunds/folder.yaml", "Refunds");
    let old = plain("http://localhost:3000");
    let usual = plain("http://localhost:8080");
    let mut content = CardContent {
        name: VarName::parse(card_name(state)).expect("the names of the gallery are valid"),
        in_use: used(usual.clone(), Level::Environment, dev()),
        is_secret_somewhere: false,
        collection: Ok(slot(orders(), old.clone(), Overridden)),
        environment: slot(dev(), usual, InUse),
    };
    match state {
        "card-secret" | "card-revealed" | "card-lines" => {
            content.is_secret_somewhere = true;
            content.in_use = used(Some(SECRET), Level::Environment, dev());
            content.collection = Ok(slot(orders(), None, Empty));
            content.environment = slot(dev(), Some(SECRET), InUse);
        }
        "card-none" => {
            content.in_use = None;
            content.collection = Ok(slot(orders(), None, Empty));
            content.environment = slot(dev(), None, Empty);
        }
        "card-script" => {
            content.in_use = used(plain("1042"), Level::Environment, dev()).map(|one| CardInUse {
                source: ValueSource::LocalFile,
                ..one
            });
            content.collection = Ok(slot(orders(), None, Empty));
            content.environment = slot(dev(), plain("1001"), Overridden);
        }
        "card-global" => {
            content.in_use = used(old.clone(), Level::Collection, orders());
            content.collection = Ok(slot(orders(), old, InUse));
            content.environment = slot(holder("globals.yaml", "Global"), None, Empty);
        }
        "card-folder" => {
            let folder = Level::Folder { depth: 0 };
            content.in_use = used(plain("customer-request"), folder, refunds);
            content.collection = Ok(slot(orders(), plain("other"), Overridden));
            content.environment = slot(dev(), None, Empty);
        }
        "card-draft" => {
            content.environment = slot(dev(), plain("http://localhost:9000"), InUse);
            content.environment.is_in_a_draft = true;
        }
        "card-elsewhere" => {
            content.is_secret_somewhere = true;
            content.in_use = used(plain("4820"), Level::Environment, dev());
            content.collection = Ok(slot(orders(), None, Empty));
            content.environment = slot(dev(), plain("4820"), InUse);
        }
        "card-alone" => {
            content.in_use = used(plain("shop-12"), Level::Environment, dev());
            content.collection = Err(NoCollection::HeaderSet);
            content.environment = slot(dev(), plain("shop-12"), InUse);
        }
        _ => {}
    }
    content
}

fn card_typing(state: &str) -> Option<(&'static str, bool)> {
    match state {
        "card-edit" => Some(("http://localhost:4000", false)),
        "card-saved" | "card-failed" | "card-saving" | "card-changed" => {
            Some(("http://localhost:4000", true))
        }
        "card-guess" => Some(("https://ci:demo-not-real@api.example.com", true)),
        "card-elsewhere" => Some(("4821", true)),
        _ => None,
    }
}

impl Card {
    fn new(state: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = format!("{{{{{}}}}}/orders", card_name(state));
        let url = cx.new(|cx| VariableText::new(text, window, cx));
        let card = cx.new(VariableCard::new);
        let follows = VariableCard::follow(&card, &url, window, cx);
        let hears = cx.subscribe_in(&card, window, |page, card, event, window, cx| {
            let outcome = page.outcome();
            card.update(cx, |card, cx| match event {
                CardEvent::Opened(_) => card.show(card_content(&page.state), window, cx),
                CardEvent::RevealAsked(side) => {
                    let value = match page.state.as_str() {
                        "card-lines" => "made-up-first-line\nmade-up-second-line",
                        _ => "demo-dev-not-real",
                    };
                    card.reveal(*side, &SecretValue::new(value), window, cx);
                }
                CardEvent::SaveAsked { .. } => {
                    if let Some((outcome, content)) = outcome {
                        card.tell(outcome, content, window, cx);
                    }
                }
                _ => {}
            });
        });
        Self {
            state: state.to_owned(),
            url,
            card,
            _hears: [follows, hears],
        }
    }

    fn outcome(&self) -> Option<(CardOutcome, CardContent)> {
        let mut content = card_content(&self.state);
        let outcome = match self.state.as_str() {
            "card-saved" => {
                content.environment.value = plain("http://localhost:4000");
                CardOutcome::Saved
            }
            "card-changed" => {
                content.environment.value = plain("http://localhost:7000");
                CardOutcome::ChangedElsewhere
            }
            "card-failed" => CardOutcome::Failed("dev.yaml is read-only.".into()),
            "card-guess" => CardOutcome::NeedsAnswer(CardQuestion::LooksSecret { copy_of: None }),
            "card-elsewhere" => CardOutcome::NeedsAnswer(CardQuestion::SecretElsewhere {
                title: "staging".into(),
            }),
            _ => return None,
        };
        Some((outcome, content))
    }
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let known = match self.state.as_str() {
            "card-none" => KnownNames::from_iter([]),
            state => [card_content(state).name].into_iter().collect(),
        };
        div()
            .size_full()
            .px(px(78.))
            .pt(px(80.))
            .child(VariableField::new("url", "URL", &self.url).names(&known))
            .child(self.card.clone())
    }
}

fn press(keys: &'static str, window: &mut Window, cx: &mut App) {
    if let Ok(key) = Keystroke::parse(keys) {
        window.dispatch_keystroke(key.clone(), cx);
        window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: key }), cx);
    }
}

fn act(state: &str, step: usize, window: &mut Window, cx: &mut App) {
    match step {
        1 => {
            window.focus_next(cx);
            press("cmd-left", window, cx);
        }
        2 => press("alt-enter", window, cx),
        3 => {
            if let Some((text, _)) = card_typing(state) {
                press("cmd-a", window, cx);
                for letter in text.chars() {
                    let key = Keystroke {
                        key: letter.to_string(),
                        key_char: Some(letter.to_string()),
                        ..Keystroke::default()
                    };
                    window.dispatch_keystroke(key, cx);
                }
            } else if matches!(state, "card-revealed" | "card-lines") {
                press("tab", window, cx);
            }
        }
        4 if card_typing(state).is_some_and(|(_, is_saved)| is_saved) => {
            press("enter", window, cx);
        }
        4 if matches!(state, "card-revealed" | "card-lines") => press("enter", window, cx),
        _ => {}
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
        card if card.starts_with("card") => cx.new(|cx| Card::new(card, window, cx)).into(),
        "variables" => cx.new(|cx| Fields::new(window, cx)).into(),
        "code" | "code-find" | "script" | "xml" | "graphql" | "markdown-code" => {
            cx.new(|cx| Code::new(state, window, cx)).into()
        }
        "docs" => cx.new(|_| Docs).into(),
        editor if editor.starts_with("editor") => docs_editor(editor, window, cx).into(),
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
            window.activate_window();
            let content = content(state, window, cx);
            let page = cx.new(|_| Page { content });
            cx.new(|cx| Root::new(page, window, cx))
        })
        .map_err(|error| error.to_string())?;
    for step in 0..8 {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            if state.starts_with("card") {
                act(state, step, window, cx);
            }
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
    let height: f32 = arguments
        .next()
        .and_then(|height| height.parse().ok())
        .unwrap_or(420.);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let is_wanted = |state: &&str| wanted == "all" || wanted.split(',').any(|one| one == *state);
    for state in STATES.into_iter().filter(is_wanted) {
        for (scheme, name, language) in
            [(Scheme::Light, "light", "en"), (Scheme::Dark, "dark", "th")]
        {
            let file = folder.join(format!("{state}-{name}-{width}.png"));
            picture(state, scheme, language, (width, height))?
                .save(&file)
                .map_err(|error| error.to_string())?;
            println!("{}", file.display());
        }
    }
    Ok(())
}
