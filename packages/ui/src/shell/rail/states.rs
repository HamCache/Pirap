use gpui_kit::{Context, Point, Window, px};
use pirap_domain::RailMenu;

use super::hold::{Hold, Lifted, Stage};
use crate::shell::Shell;

pub(crate) fn show(
    shell: &mut Shell,
    state: &str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> bool {
    shell.rail.update(cx, |rail, cx| match state {
        "drag" => {
            rail.hold = Some(Hold {
                menu: RailMenu::Environment,
                from: Point::default(),
                stage: Stage::Lifted(Lifted {
                    by: px(-96.),
                    gap: Some(3),
                    _escape: None,
                }),
            });
            cx.notify();
            true
        }
        "menu" => {
            rail.open_menu(RailMenu::Environment, window, cx);
            window.on_next_frame(|window, _| window.refresh());
            true
        }
        _ => false,
    })
}
