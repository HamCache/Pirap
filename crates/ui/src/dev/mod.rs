mod git;
pub mod states;

use gpui_kit::{App, AppContext as _, px, size};
use pirap_application::SettingChange;
use pirap_domain::{LanguageCode, Theme};

use crate::desk::Backend;
use crate::icons::Assets;
use crate::text::{TimeZone, set_time_zone};
use crate::window::{Launch, open, prepare};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub state: String,
    pub theme: Theme,
    pub language: LanguageCode,
    pub is_background: bool,
}

pub fn run(backend: Backend, picture: Picture) {
    let settings = backend.app.settings();
    settings.change(SettingChange::Theme(picture.theme));
    settings.change(SettingChange::Language(picture.language));
    let launch = Launch {
        is_background: picture.is_background,
        ..Launch::default()
    };
    gpui_kit::application()
        .with_assets(Assets)
        .run(move |cx: &mut App| {
            prepare(cx);
            set_time_zone(TimeZone::UTC, cx);
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            let opening = open(backend, &launch, cx);
            cx.spawn(async move |cx| {
                let shown = match opening.await {
                    Ok((window, desk)) => cx.update_window(window, |_, window, cx| {
                        if !states::is_chooser(&picture.state) {
                            let (width, height) = crate::window::FULL;
                            window.resize(size(px(width), px(height)));
                        }
                        let shell = desk.read(cx).shell.clone();
                        shell.update(cx, |shell, cx| {
                            states::show(shell, &picture.state, window, cx)
                        });
                    }),
                    Err(error) => Err(error),
                };
                if let Err(error) = shown {
                    eprintln!("Pirap could not show the state: {error}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            if !launch.is_background {
                cx.activate(true);
            }
        });
}
