#[path = "../tests/common/mod.rs"]
mod common;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, HeadlessAppContext, Window, div, px, size};
use pirap_domain::{LanguageCode, Settings, Theme};
use pirap_icons::Assets;
use pirap_themes::{Scheme, painted, window_fill};
use pirap_ui::desk::Desk;
use pirap_ui::screens::settings::model::SettingsModel;
use pirap_ui::window::{CHOOSER, FULL, SMALLEST};

use common::{Fakes, start};
use pirap_ui::dev::states::{STATES, is_chooser, show};

struct OnBackdrop {
    desk: Entity<Desk>,
    scheme: Scheme,
}

impl Render for OnBackdrop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let backdrop = || painted(window_fill(self.scheme), 0., 1.);
        div()
            .size_full()
            .child(backdrop())
            .child(backdrop())
            .child(div().absolute().inset_0().child(self.desk.clone()))
    }
}

#[derive(Clone, Copy)]
enum Room {
    Usual,
    Smallest,
}

fn picture(
    state: &str,
    theme: Theme,
    language: &str,
    room: Room,
) -> Result<image::RgbaImage, String> {
    let platform = gpui_kit::platform::current_platform(true);
    let mut cx = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(start);
    let spoken = LanguageCode::parse(language).map_err(|error| error.to_string())?;
    let settings = Settings {
        theme,
        language: spoken.clone(),
        ..Settings::default()
    };
    let (width, height) = match room {
        Room::Smallest => SMALLEST,
        Room::Usual if is_chooser(state) => CHOOSER,
        Room::Usual => FULL,
    };
    let bounds = size(px(width), px(height));
    let backend = Fakes::with(settings).backend();
    let mut desk = None;
    let window = cx
        .open_window(bounds, |window, cx| {
            let view = cx.new(|cx| Desk::new(backend, window, cx));
            desk = Some(view.clone());
            let scheme = match theme {
                Theme::Dark => Scheme::Dark,
                Theme::Light | Theme::System => Scheme::Light,
            };
            let view = cx.new(|_| OnBackdrop { desk: view, scheme });
            cx.new(|cx| Root::new(view, window, cx))
        })
        .map_err(|error| error.to_string())?;
    let desk = desk.ok_or("the window was not built")?;
    cx.run_until_parked();
    let is_known = cx
        .update_window(window.into(), |_, window, cx| {
            let shell = desk.read(cx).shell.clone();
            shell.update(cx, |shell, cx| {
                let is_known = show(shell, state, window, cx);
                shell.settings.update(cx, |screen, cx| {
                    let model = SettingsModel {
                        language: spoken.clone(),
                        ..screen.model.clone()
                    };
                    screen.set(model, window, cx);
                });
                is_known
            })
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
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    let usual = ["target/shots", "all", "dark,light", "th,en", "usual"];
    if arguments.len() > usual.len() {
        return Err("shot [folder] [state,…|all] [light,dark] [en,th] [usual|smallest]".to_owned());
    }
    let missing = &usual[arguments.len()..];
    arguments.extend(missing.iter().map(|usual| (*usual).to_owned()));
    let [folder, states, themes, languages, room] = arguments.as_slice() else {
        return Err("a usual value stands in for each missing one".to_owned());
    };
    let room = match room.as_str() {
        "usual" => Room::Usual,
        "smallest" => Room::Smallest,
        _ => return Err(format!("there is no size {room}")),
    };
    let states: Vec<&str> = if states == "all" {
        STATES.to_vec()
    } else {
        states.split(',').collect()
    };
    let folder = PathBuf::from(folder);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    for state in states {
        for theme in themes.split(',') {
            for language in languages.split(',') {
                let wanted = match theme {
                    "light" => Theme::Light,
                    "dark" => Theme::Dark,
                    _ => return Err(format!("there is no theme {theme}")),
                };
                let file = folder.join(format!("{state}-{theme}-{language}.png"));
                picture(state, wanted, language, room)?
                    .save(&file)
                    .map_err(|error| error.to_string())?;
                println!("{}", file.display());
            }
        }
    }
    Ok(())
}
