use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{BoxShadow, Context, Role, Task, Window, black, deferred, div, px};

use super::{IconButton, Named as _, rich};
use crate::icons::Icon;
use crate::text::Msg;
use crate::theme::tokens;

const SHOWN_FOR: Duration = Duration::from_secs(5);
const TOAST_LAYER: usize = 3;
const ABOVE_THE_COMMIT_BAR: f32 = 176.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Toast {
    Done(Msg),
    Committed(Msg),
    Problem(Msg),
}

impl Toast {
    pub fn message(&self) -> &Msg {
        match self {
            Self::Done(message) | Self::Committed(message) | Self::Problem(message) => message,
        }
    }

    fn is_problem(&self) -> bool {
        matches!(self, Self::Problem(_))
    }
}

#[derive(Default)]
pub struct Toasts {
    shown: Option<Toast>,
    waiting: Vec<Toast>,
    showing: Option<Task<()>>,
}

impl Toasts {
    pub fn show(&mut self, toast: Toast, cx: &mut Context<Self>) {
        let is_new_problem =
            self.showing.is_some() && self.shown.as_ref().is_some_and(Toast::is_problem);
        if !is_new_problem {
            self.present(Some(toast), cx);
        } else if self.shown.as_ref() != Some(&toast) && !self.waiting.contains(&toast) {
            self.waiting.retain(Toast::is_problem);
            self.waiting.push(toast);
        }
    }

    fn present(&mut self, toast: Option<Toast>, cx: &mut Context<Self>) {
        self.showing = toast.is_some().then(|| {
            cx.spawn(async move |toasts, cx| {
                cx.background_executor().timer(SHOWN_FOR).await;
                let _ = toasts.update(cx, |toasts, cx| toasts.time_is_up(cx));
            })
        });
        self.shown = toast;
        cx.notify();
    }

    fn time_is_up(&mut self, cx: &mut Context<Self>) {
        self.showing = None;
        let stays = self.shown.as_ref().is_some_and(Toast::is_problem);
        if !stays || !self.waiting.is_empty() {
            self.dismiss(cx);
        }
    }

    pub fn withdraw(&mut self, is_about: impl Fn(&Msg) -> bool, cx: &mut Context<Self>) {
        self.waiting.retain(|toast| !is_about(toast.message()));
        if self.shown().map(Toast::message).is_some_and(is_about) {
            self.dismiss(cx);
        }
    }

    pub fn shown(&self) -> Option<&Toast> {
        self.shown.as_ref()
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        let next = (!self.waiting.is_empty()).then(|| self.waiting.remove(0));
        self.present(next, cx);
    }
}

impl Render for Toasts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx);
        let toast = self.shown.clone().map(|toast| {
            let (icon, ink, role) = match toast {
                Toast::Done(_) | Toast::Committed(_) => (Icon::Check, tokens.green, Role::Status),
                Toast::Problem(_) => (Icon::Warning, tokens.red, Role::Alert),
            };
            let is_committed = matches!(toast, Toast::Committed(_));
            let place = div().absolute().flex().map(|place| {
                if is_committed {
                    place.bottom(px(ABOVE_THE_COMMIT_BAR)).right(px(18.))
                } else {
                    place.bottom(px(20.)).left_0().right_0().justify_center()
                }
            });
            deferred(
                place.child(
                    div()
                        .id("toast")
                        .test_support()
                        .role(role)
                        .named(toast.message().text(cx))
                        .occlude()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .max_w(px(560.))
                        .pl(px(14.))
                        .map(|toast| {
                            if is_committed {
                                toast.gap(px(9.)).pr(px(14.)).py(px(10.)).rounded(px(11.))
                            } else {
                                toast.pr(px(6.)).py(px(5.)).rounded(px(12.))
                            }
                        })
                        .border_1()
                        .border_color(tokens.line)
                        .bg(tokens.popover)
                        .shadow(vec![
                            BoxShadow::new(px(0.), px(12.), black().opacity(0.3))
                                .blur_radius(px(32.)),
                        ])
                        .child(icon.sized(16.).text_color(ink))
                        .child(rich(toast.message(), cx).min_w_0())
                        .children((!is_committed).then(|| {
                            IconButton::new(
                                "dismiss-toast",
                                Icon::Close,
                                Msg::CommonDismiss.text(cx),
                            )
                            .on_click(cx.listener(|toasts, _, _, cx| toasts.dismiss(cx)))
                        })),
                ),
            )
            .with_priority(TOAST_LAYER)
        });
        div().children(toast)
    }
}
