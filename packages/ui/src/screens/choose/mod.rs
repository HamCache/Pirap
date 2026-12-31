pub mod model;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod states;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, ExternalPaths, FontWeight, MouseButton, PathPromptOptions, Role,
    SharedString, Window, WindowControlArea, div, img, px, relative,
};
use pirap_application::ports::Inspection;
use pirap_components::{Button, Named as _, Press, rich, words};
use pirap_domain::BranchKey;
use pirap_icons::{Icon, app_picture};
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::screens::choose::model::{Chooser, Recent, Trouble, TroubleReason};
use crate::shared::{Command, Outbox, home_path, importable_name};
use crate::shell::brand_controls;

pub struct ChooseScreen {
    pub model: Chooser,
    outbox: Outbox,
}

impl ChooseScreen {
    pub fn new(outbox: Outbox) -> Self {
        Self {
            model: Chooser::default(),
            outbox,
        }
    }

    pub fn set(&mut self, model: Chooser, cx: &mut Context<Self>) {
        self.model = model;
        cx.notify();
    }

    pub fn ask_for_folder(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(Msg::ChooseButton.text(cx)),
        });
        let outbox = self.outbox.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(folder) = paths.into_iter().next()
            {
                cx.update(|cx| outbox.send(Command::InspectFolder(folder), cx));
            }
        })
        .detach();
    }

    fn on_drop(&mut self, paths: &ExternalPaths, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(folder) = paths.paths().first() {
            self.outbox.send(Command::InspectFolder(folder.clone()), cx);
        }
    }

    fn hero(&self, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        div()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .w(relative(0.5))
            .h_full()
            .p(px(24.))
            .text_center()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(52.))
                    .window_control_area(WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move()),
            )
            .child(img(app_picture()).size(px(132.)))
            .child(
                words(Msg::ChooseTitle.text(cx))
                    .mt(px(12.))
                    .text_size(px(30.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(
                words(Msg::ChooseAbout.text(cx))
                    .mt(px(7.))
                    .max_w(px(230.))
                    .text_color(tokens.muted),
            )
            .child(
                div().mt(px(23.)).child(
                    Button::new("choose-folder", Msg::ChooseButton.text(cx))
                        .primary()
                        .icon(Icon::Folder)
                        .disabled(self.model.is_busy)
                        .on_click(cx.listener(|screen, _, _, cx| screen.ask_for_folder(cx))),
                ),
            )
            .child(
                words(Msg::ChooseDrop.text(cx))
                    .mt(px(7.))
                    .text_size(px(12.))
                    .text_color(tokens.muted),
            )
            .into_any_element()
    }

    fn recent_row(&self, index: usize, recent: &Recent, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let name = recent.root.folder_name();
        let path = home_path(recent.root.as_path());
        let branch = recent.branch.as_ref().map(|branch| match branch {
            BranchKey::Named(name) => (true, SharedString::from(name.to_string())),
            BranchKey::Detached(commit) => (true, commit.short().to_owned().into()),
            BranchKey::NoGit => (false, Msg::ChooseNoGit.text(cx)),
        });
        let root = recent.root.clone();
        let opened = recent.opened.text(cx);
        Press::new(("recent", index), format!("{name}, {path}, {opened}"))
            .radius(10.)
            .ring_inside()
            .w_full()
            .justify_start()
            .gap(px(12.))
            .p(px(10.))
            .hover(|style| style.bg(tokens.tint))
            .disabled(self.model.is_busy)
            .on_click(cx.listener(move |screen, _, _, cx| {
                screen.outbox.send(Command::OpenWorkspace(root.clone()), cx);
            }))
            .child(Icon::Folder.sized(16.).text_color(tokens.ink))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_left()
                    .child(words(name).font_weight(FontWeight::SEMIBOLD).truncate())
                    .child(
                        words(path)
                            .text_size(px(11.5))
                            .text_color(tokens.muted)
                            .truncate(),
                    ),
            )
            .children(branch.map(|(has_git, name)| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.))
                    .max_w(px(180.))
                    .text_size(px(12.))
                    .text_color(tokens.muted)
                    .children(has_git.then(|| Icon::Branch.sized(14.).text_color(tokens.muted)))
                    .child(words(name).truncate())
            }))
            .child(
                words(opened)
                    .flex_none()
                    .min_w(px(62.))
                    .text_right()
                    .text_size(px(12.))
                    .text_color(tokens.muted),
            )
            .into_any_element()
    }

    fn recent(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.model.recent.is_empty() {
            return div()
                .px(px(26.))
                .child(title(Msg::ChooseFirst.text(cx)))
                .child(
                    words(Msg::ChooseFirstAbout.text(cx))
                        .my(px(13.))
                        .text_color(tokens(cx).muted),
                )
                .into_any_element();
        }
        let recent = self.model.recent.clone();
        let rows: Vec<AnyElement> = recent
            .iter()
            .enumerate()
            .map(|(index, recent)| self.recent_row(index, recent, cx))
            .collect();
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .px(px(16.))
            .child(div().px(px(10.)).child(title(Msg::ChooseRecent.text(cx))))
            .child(
                div()
                    .id("recent")
                    .role(Role::List)
                    .named(Msg::ChooseRecent.text(cx))
                    .mt(px(8.))
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
            .into_any_element()
    }

    fn chosen(&self, inspection: &Inspection, cx: &mut Context<Self>) -> AnyElement {
        let git = match &inspection.branch {
            BranchKey::Named(branch) => Msg::ChooseOnBranch {
                branch: branch.to_string(),
            },
            BranchKey::Detached(commit) => Msg::ChooseDetached {
                commit: commit.short().to_owned(),
            },
            BranchKey::NoGit => Msg::ChooseNotGit,
        };
        let found: Vec<String> = inspection
            .found
            .iter()
            .filter_map(|found| importable_name(found, &inspection.root))
            .collect();
        let found = match found.as_slice() {
            [] => None,
            [file] => Some(Msg::ChooseFoundOne { file: file.clone() }),
            [file, other] => Some(Msg::ChooseFoundTwo {
                file: file.clone(),
                other: other.clone(),
            }),
            [file, other, more @ ..] => Some(Msg::ChooseFoundMany {
                file: file.clone(),
                other: other.clone(),
                count: more.len().to_string(),
            }),
        };
        let folder = if inspection.is_pirap_workspace {
            Msg::ChooseHasPirap
        } else {
            Msg::ChooseCreates
        };
        let facts = [
            (Icon::Branch, Some(git)),
            (Icon::Download, found),
            (Icon::Lock, Some(folder)),
        ];
        let root = inspection.root.clone();
        let tokens = tokens(cx);
        div()
            .px(px(26.))
            .child(title(inspection.root.folder_name()))
            .child(
                words(home_path(inspection.root.as_path()))
                    .mt(px(13.))
                    .text_color(tokens.muted),
            )
            .child(div().mt(px(13.)).flex().flex_col().gap(px(10.)).children(
                facts.into_iter().filter_map(|(icon, message)| {
                    message.map(|message| {
                        div()
                            .flex()
                            .gap(px(10.))
                            .child(
                                div()
                                    .pt(px(2.))
                                    .child(icon.sized(16.).text_color(tokens.accent)),
                            )
                            .child(rich(&message, cx).flex_1().min_w_0())
                    })
                }),
            ))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .mt(px(14.))
                    .child(
                        Button::new("leave-folder", Msg::CommonCancel.text(cx)).on_click(
                            cx.listener(|screen, _, _, cx| {
                                screen.outbox.send(Command::LeaveInspection, cx);
                            }),
                        ),
                    )
                    .child(
                        Button::new("open-workspace", Msg::ChooseOpen.text(cx))
                            .primary()
                            .disabled(self.model.is_busy)
                            .on_click(cx.listener(move |screen, _, _, cx| {
                                screen.outbox.send(Command::OpenWorkspace(root.clone()), cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn trouble(&self, trouble: &Trouble, cx: &mut Context<Self>) -> AnyElement {
        let path = home_path(&trouble.path).to_string();
        let reason = match &trouble.reason {
            TroubleReason::NotFound => Msg::ChooseNotFound { path },
            TroubleReason::NoPermission => Msg::ChooseNoPermission { path },
            TroubleReason::NewerFormat(format) => Msg::ChooseNewer {
                path,
                format: format.get().to_string(),
            },
            TroubleReason::NotAFolder => Msg::ChooseNotAFolder { path },
            TroubleReason::Unreadable => Msg::ChooseUnreadable { path },
        };
        let name = trouble.path.file_name().map_or_else(
            || trouble.path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let known = self
            .model
            .recent
            .iter()
            .find(|recent| recent.root.as_path() == trouble.path)
            .map(|recent| recent.root.clone());
        div()
            .id("choose-trouble")
            .role(Role::Alert)
            .px(px(26.))
            .child(title(Msg::ChooseFailed { name }.text(cx)))
            .child(rich(&reason, cx).mt(px(13.)))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .mt(px(14.))
                    .child(match known {
                        Some(root) => Button::new("forget", Msg::ChooseRemove.text(cx)).on_click(
                            cx.listener(move |screen, _, _, cx| {
                                screen
                                    .outbox
                                    .send(Command::ForgetWorkspace(root.clone()), cx);
                            }),
                        ),
                        None => Button::new("leave-trouble", Msg::CommonClose.text(cx)).on_click(
                            cx.listener(|screen, _, _, cx| {
                                screen.outbox.send(Command::LeaveInspection, cx);
                            }),
                        ),
                    })
                    .child(
                        Button::new("locate", Msg::ChooseLocate.text(cx))
                            .primary()
                            .on_click(cx.listener(|screen, _, _, cx| screen.ask_for_folder(cx))),
                    ),
            )
            .into_any_element()
    }
}

fn title(text: impl Into<SharedString>) -> impl IntoElement {
    words(text).text_size(px(16.)).font_weight(FontWeight::BOLD)
}

impl Render for ChooseScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx);
        let side = match (self.model.trouble.clone(), self.model.chosen.clone()) {
            (Some(trouble), _) => self.trouble(&trouble, cx),
            (None, Some(inspection)) => self.chosen(&inspection, cx),
            (None, None) => self.recent(cx),
        };
        div()
            .id("choose")
            .flex()
            .size_full()
            .on_drop(cx.listener(Self::on_drop))
            .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(tokens.tint))
            .child(self.hero(cx))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .w(relative(0.5))
                    .h_full()
                    .pt(px(70.))
                    .pb(px(26.))
                    .border_l_1()
                    .border_color(tokens.line)
                    .bg(tokens.panel)
                    .child(div().relative().flex().flex_col().min_h_0().child(side))
                    .child(
                        div()
                            .absolute()
                            .top(px(12.))
                            .right(px(14.))
                            .child(brand_controls(&self.outbox, cx)),
                    ),
            )
    }
}
