use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};
use pirap_application::ports::NotPrivate;

use super::banner::problem_with;
use super::{Button, IconButton, rich};
use crate::icons::Icon;
use crate::model::Leak;
use crate::text::{Msg, digits};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeakOf {
    Save,
    History,
    Workspace { files: usize },
}

pub fn leak_box(
    leak: &Leak,
    of: LeakOf,
    has_copied: bool,
    on_copy: impl Fn(&String, &mut Window, &mut App) + 'static,
    close: Option<IconButton>,
    cx: &App,
) -> AnyElement {
    let file = leak.name().to_owned();
    let rule = leak.rule();
    let (title, about) = match (of, leak.reason) {
        (LeakOf::Save, NotPrivate::TrackedByGit) => {
            (Msg::LeakSaveTracked { file }, Msg::LeakSaveTrackedAbout)
        }
        (LeakOf::Save, NotPrivate::NotIgnored) => {
            (Msg::LeakSaveOpen { file }, Msg::LeakSaveOpenAbout { rule })
        }
        (LeakOf::History, NotPrivate::TrackedByGit) => (
            Msg::LeakHistoryTracked { file },
            Msg::LeakHistoryTrackedAbout,
        ),
        (LeakOf::History, NotPrivate::NotIgnored) => (
            Msg::LeakHistoryOpen { file },
            Msg::LeakHistoryOpenAbout { rule },
        ),
        (LeakOf::Workspace { files }, reason) => {
            let title = Msg::LeakFoundTitle {
                count: digits(files),
                file,
            };
            let about = match reason {
                NotPrivate::TrackedByGit => Msg::LeakFoundTrackedAbout,
                NotPrivate::NotIgnored => Msg::LeakFoundOpenAbout { rule },
            };
            (title, about)
        }
    };
    let command = leak.command().map(|command| {
        let label = Msg::BranchCopyCommand {
            command: command.clone(),
        };
        div()
            .flex()
            .mt(px(9.))
            .child(
                Button::new("copy-command", command.clone())
                    .accessibility_label(label.text(cx))
                    .icon(if has_copied { Icon::Check } else { Icon::Copy })
                    .code()
                    .max_w_full()
                    .overflow_hidden()
                    .on_click(move |_, window, cx| on_copy(&command, window, cx)),
            )
            .into_any_element()
    });
    problem_with(
        "git-could-take-it",
        title.text(cx),
        rich(&title, cx),
        rich(&about, cx),
        command.into_iter().collect(),
        cx,
    )
    .test_support()
    .flex_none()
    .mx(px(16.))
    .my(px(14.))
    .children(close)
    .into_any_element()
}
