use std::sync::Arc;
use std::time::Instant;

use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::{Entity, HeadlessAppContext, Keystroke, px, size};
use pirap_components::{MarkdownEditor, MarkdownPanes};
use pirap_domain::Theme;
use pirap_icons::Assets;
use pirap_themes::{Scheme, wear};

const LENGTH: usize = 200 * 1024;
const LETTERS: usize = 400;
const FRAME: f64 = 16.7;
const PART: &str = "## Answers\n\nCreates an order from the **cart**. ต้องล็อกอินก่อนส่ง ไม่อย่างนั้นได้ `401`\n\n\
    | Status | Meaning |\n| --- | --- |\n| `201` | สร้างคำสั่งซื้อแล้ว |\n\n- [x] dev\n- [ ] staging\n\n";

fn typed(panes: MarkdownPanes) -> Result<Vec<f64>, String> {
    let platform = gpui_kit::platform::current_platform(true);
    let mut cx = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        wear(Scheme::Light, Theme::Light, cx);
    });
    let mut opened: Option<Entity<MarkdownEditor>> = None;
    let window = cx
        .open_window(size(px(1280.), px(800.)), |window, cx| {
            window.activate_window();
            let text = PART.repeat(LENGTH / PART.len() + 1);
            let caret = PART.len() * (LENGTH / PART.len() / 2) + "## Answers\n\nCreates".len();
            let editor = cx.new(|cx| {
                let mut editor = MarkdownEditor::new("docs", "Docs", text, window, cx);
                editor.set_panes(panes, cx);
                editor.focus(window, cx);
                let state = editor.code().read(cx).editor().clone();
                state.update(cx, |state, cx| state.set_selected_range(caret..caret, cx));
                editor
            });
            opened = Some(editor.clone());
            cx.new(|cx| Root::new(editor, window, cx))
        })
        .map_err(|error| error.to_string())?;
    let mut times = Vec::new();
    for letter in 0..LETTERS + 20 {
        let key = if letter % 6 == 5 { "space" } else { "a" };
        let key = Keystroke::parse(key).map_err(|error| error.to_string())?;
        let started = Instant::now();
        cx.update_window(window.into(), |_, window, cx| {
            window.dispatch_keystroke(key.with_simulated_ime(), cx);
            window.draw(cx).clear(cx);
        })
        .map_err(|error| error.to_string())?;
        if letter >= 20 {
            times.push(started.elapsed().as_secs_f64() * 1000.);
        }
        if letter % 40 == 0 {
            cx.run_until_parked();
        }
    }
    let editor = opened.ok_or("no editor")?;
    let length = cx.update(|cx| editor.read(cx).text(cx).len());
    let wanted = PART.len() * (LENGTH / PART.len() + 1) + LETTERS + 20;
    if length != wanted {
        return Err(format!("{length} bytes instead of {wanted}"));
    }
    times.sort_by(f64::total_cmp);
    Ok(times)
}

fn main() -> Result<(), String> {
    let mut is_slow = false;
    for panes in [MarkdownPanes::Write, MarkdownPanes::SideBySide] {
        let times = typed(panes)?;
        let at = |part: usize| times[(times.len() * part / 100).min(times.len() - 1)];
        println!(
            "{panes:?}: p50 {:.2} ms, p95 {:.2} ms, worst {:.2} ms, budget {FRAME} ms",
            at(50),
            at(95),
            at(100)
        );
        is_slow |= at(95) > FRAME;
    }
    if is_slow {
        return Err("typing is over the budget".to_owned());
    }
    Ok(())
}
