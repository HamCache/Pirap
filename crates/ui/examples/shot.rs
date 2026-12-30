#[path = "../tests/common/mod.rs"]
mod common;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::{HeadlessAppContext, px, size};
use pirap_domain::{LanguageCode, Settings, Theme};
use pirap_ui::desk::Desk;
use pirap_ui::icons::Assets;

use common::{Fakes, start};
use pirap_ui::dev::states::{STATES, is_chooser, show};

fn picture(state: &str, theme: Theme, language: &str) -> Result<image::RgbaImage, String> {
    let platform = gpui_kit::platform::current_platform(true);
    let mut cx = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(start);
    let settings = Settings {
        theme,
        language: LanguageCode::parse(language).map_err(|error| error.to_string())?,
        ..Settings::default()
    };
    let bounds = if is_chooser(state) {
        size(px(980.), px(620.))
    } else {
        size(px(1280.), px(800.))
    };
    let backend = Fakes::with(settings).backend();
    let mut desk = None;
    let window = cx
        .open_window(bounds, |window, cx| {
            let view = cx.new(|cx| Desk::new(backend, window, cx));
            desk = Some(view.clone());
            cx.new(|cx| Root::new(view, window, cx))
        })
        .map_err(|error| error.to_string())?;
    let desk = desk.ok_or("the window was not built")?;
    cx.run_until_parked();
    let is_known = cx
        .update_window(window.into(), |_, window, cx| {
            let shell = desk.read(cx).shell.clone();
            shell.update(cx, |shell, cx| show(shell, state, window, cx))
        })
        .map_err(|error| error.to_string())?;
    if !is_known {
        return Err(format!("there is no state {state}"));
    }
    for _ in 0..3 {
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
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [folder, states, themes, languages] = arguments.as_slice() else {
        return Err("shot <folder> <state,…|all> <light,dark> <en,th>".to_owned());
    };
    let states: Vec<&str> = if states == "all" {
        STATES.to_vec()
    } else {
        states.split(',').collect()
    };
    let folder = PathBuf::from(folder);
    for state in states {
        for theme in themes.split(',') {
            for language in languages.split(',') {
                let wanted = match theme {
                    "light" => Theme::Light,
                    "dark" => Theme::Dark,
                    _ => return Err(format!("there is no theme {theme}")),
                };
                let file = folder.join(format!("{state}-{theme}-{language}.png"));
                picture(state, wanted, language)?
                    .save(&file)
                    .map_err(|error| error.to_string())?;
                println!("{}", file.display());
            }
        }
    }
    Ok(())
}
