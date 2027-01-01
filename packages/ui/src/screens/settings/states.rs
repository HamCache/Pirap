use std::num::NonZeroU32;

use gpui_kit::{Context, Window};
use pirap_domain::{FormatVersion, HistoryLimits};

use crate::screens::settings::model::{
    BrokenSettings, LimitChange, SettingsModel, SettingsPage, Stored,
};
use crate::shared::Menu;
use crate::shell::Shell;

pub fn settings() -> SettingsModel {
    SettingsModel {
        file: std::env::home_dir()
            .unwrap_or_default()
            .join("Library/Application Support/Pirap/settings.yaml"),
        version: env!("CARGO_PKG_VERSION").into(),
        workspace: Some("axum-shop".into()),
        stored: Some(Stored {
            entries: 1284,
            bytes: 38_000_000,
        }),
        clears: Some(Stored {
            entries: 612,
            bytes: 17_000_000,
        }),
        ..SettingsModel::default()
    }
}

pub fn over() -> SettingsModel {
    let limits = HistoryLimits {
        megabytes: 25.try_into().expect("25 is not zero"),
        ..HistoryLimits::default()
    };
    SettingsModel {
        lower: Some(LimitChange {
            limits,
            removes: Stored {
                entries: 471,
                bytes: 13_000_000,
            },
        }),
        ..settings()
    }
}

pub(crate) fn show(
    shell: &mut Shell,
    name: &str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> bool {
    shell.show(Menu::Settings, cx);
    let (page, model) = match name {
        "general" => (SettingsPage::General, settings()),
        "history" | "confirm" => (SettingsPage::History, settings()),
        "unread" => (
            SettingsPage::History,
            SettingsModel {
                stored: None,
                clears: None,
                is_unread: true,
                ..settings()
            },
        ),
        "ask" => (
            SettingsPage::History,
            SettingsModel {
                limits_need_an_answer: true,
                ..settings()
            },
        ),
        "over" => (SettingsPage::History, over()),
        "cleared" => (
            SettingsPage::History,
            SettingsModel {
                stored: Some(Stored {
                    entries: 672,
                    bytes: 21_000_000,
                }),
                clears: Some(Stored::default()),
                cleared: Some(Stored {
                    entries: 612,
                    bytes: 17_000_000,
                }),
                ..settings()
            },
        ),
        "error" => (
            SettingsPage::General,
            SettingsModel {
                broken: Some(BrokenSettings::Invalid { line: Some(4) }),
                ..settings()
            },
        ),
        "newer" => (
            SettingsPage::General,
            SettingsModel {
                broken: Some(BrokenSettings::NewerFormat(FormatVersion::new(
                    NonZeroU32::MIN.saturating_add(1),
                ))),
                ..settings()
            },
        ),
        _ => return false,
    };
    shell.settings.update(cx, |screen, cx| {
        screen.show(page, cx);
        screen.set(model, window, cx);
        if name == "confirm" {
            screen.ask_to_clear(window, cx);
        }
    });
    true
}
