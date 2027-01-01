use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, FontWeight, Role, SharedString, Stateful, Window,
    div, px,
};
use pirap_components::{Button, Named as _, TextArea, code, rich, rich_on_muted, words};
use pirap_domain::BranchKey;
use pirap_icons::Icon;
use pirap_text::{Msg, digits, without_word_ends};
use pirap_themes::tokens;

use super::{GitScreen, Missing};
use crate::screens::branch_name;
use crate::screens::git::model::{
    CommitTrouble, FilePath, GitProblem, GitWork, LooksSecret, SecretPlace, Side, Unfinished,
};
use crate::shared::{Command, as_written};

const TALLEST: f32 = 110.;
const TALLEST_BELOW_THE_ADVICE: f32 = 74.;
const LINES_SHOWN: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Look,
    Stop,
}

fn band(
    id: impl Into<ElementId>,
    tone: Tone,
    title: &Msg,
    about: impl IntoElement,
    actions: Vec<Button>,
    cx: &App,
) -> AnyElement {
    let tokens = tokens(cx);
    let (ink, background) = match tone {
        Tone::Look => (tokens.amber, tokens.amber_bg),
        Tone::Stop => (tokens.red, tokens.red_bg),
    };
    div()
        .id(id)
        .test_support()
        .role(Role::Alert)
        .named(title.text(cx))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(11.))
        .border_t_1()
        .border_color(tokens.line)
        .bg(background)
        .child(
            div()
                .self_start()
                .mt(px(2.))
                .child(Icon::Warning.sized(16.).text_color(ink)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(rich(title, cx).font_weight(FontWeight::SEMIBOLD))
                .child(about),
        )
        .children(actions)
        .into_any_element()
}

fn about(text: &Msg, cx: &App) -> Div {
    div()
        .mt(px(2.))
        .text_color(tokens(cx).muted)
        .child(rich(text, cx))
}

fn output(id: impl Into<ElementId>, text: &str, cx: &App) -> Stateful<Div> {
    let tokens = tokens(cx);
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let first = lines.len().saturating_sub(LINES_SHOWN);
    let line = |line: &&str| {
        let line = if line.is_empty() { " " } else { line };
        code(as_written(&line.replace('\t', "    ")))
    };
    div()
        .id(id)
        .my(px(6.))
        .px(px(10.))
        .py(px(8.))
        .max_h(px(TALLEST))
        .overflow_y_scroll()
        .rounded(px(8.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.panel)
        .text_size(px(12.))
        .children(lines[first..].iter().map(line))
}

pub(in crate::screens) fn problem_band(
    id: impl Into<ElementId>,
    problem: &GitProblem,
    cx: &App,
) -> AnyElement {
    let has_text = !problem.output.trim().is_empty();
    let text = has_text.then(|| output("git-output", &problem.output, cx));
    let has_words = !problem.words_of_git.trim().is_empty();
    let words = has_words.then(|| {
        output("words-of-git", &problem.words_of_git, cx).max_h(px(TALLEST_BELOW_THE_ADVICE))
    });
    let about = div()
        .children(text)
        .child(about(&problem.about, cx))
        .children(words);
    band(id, Tone::Stop, &problem.title, about, Vec::new(), cx)
}

fn title_of_the_secrets(values: &[LooksSecret], in_message: usize) -> Option<Msg> {
    let Some((first, rest)) = values.split_first() else {
        return (in_message > 0).then_some(Msg::GitMessageLooksSecret);
    };
    let file = as_written(first.file.name()).to_string();
    let others = rest.len() + in_message;
    let count = digits(others as u64);
    let title = match (&first.place, others == 0) {
        (SecretPlace::Name(name), is_alone) => {
            let place = as_written(name).to_string();
            if is_alone {
                Msg::GitLooksSecret { place, file }
            } else {
                Msg::GitLooksSecretMany { place, file, count }
            }
        }
        (SecretPlace::Line(line), true) => Msg::GitLineLooksSecret {
            line: digits(*line as u64),
            file,
        },
        (SecretPlace::Line(line), false) => Msg::GitLineLooksSecretMany {
            line: digits(*line as u64),
            file,
            count,
        },
    };
    Some(title)
}

fn title_of_the_large_files(files: &[FilePath]) -> Option<Msg> {
    let first = files.first()?;
    Some(Msg::GitTooLargeToCheck {
        file: as_written(first.name()).to_string(),
        count: digits(files.len() as u64),
    })
}

fn line_of(line: usize, cx: &App) -> SharedString {
    let line = digits(line as u64);
    without_word_ends(&Msg::GitLine { line }.text(cx))
}

pub(crate) fn line_of_the_message(line: usize, cx: &App) -> String {
    let message = without_word_ends(&Msg::GitMessage.text(cx));
    format!("{message}: {}", line_of(line, cx))
}

pub(crate) fn place_line(value: &LooksSecret, cx: &App) -> String {
    let place = match &value.place {
        SecretPlace::Name(name) => as_written(name),
        SecretPlace::Line(line) => line_of(*line, cx),
    };
    format!("{}: {place}", as_written(value.file.as_str()))
}

fn unfinished(what: Unfinished) -> (Msg, Msg) {
    match what {
        Unfinished::Merge => (Msg::GitMerging, Msg::GitMergingAbout),
        Unfinished::Rebase => (Msg::GitRebasing, Msg::GitUnfinishedAbout),
        Unfinished::CherryPick => (Msg::GitCherryPicking, Msg::GitUnfinishedAbout),
        Unfinished::Revert => (Msg::GitReverting, Msg::GitUnfinishedAbout),
        Unfinished::Bisect => (Msg::GitBisecting, Msg::GitUnfinishedAbout),
    }
}

impl GitScreen {
    pub(super) fn is_committing(&self) -> bool {
        matches!(self.model.work, Some(GitWork::Committing { .. }))
    }

    pub fn commit(&mut self, is_confirmed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let can_commit =
            self.shows_the_commit_bar() && self.model.unfinished.is_none() && !self.is_committing();
        let Some(place) = self.model.place.clone().filter(|_| can_commit) else {
            return;
        };
        let message = self.message.read(cx).value().to_string();
        self.missing = if self.model.files.of(Side::Staged).is_empty() {
            Some(Missing::StagedFile)
        } else if message.trim().is_empty() {
            Some(Missing::Message)
        } else {
            None
        };
        if self.missing == Some(Missing::Message) {
            self.focus_the_message(window, cx);
        }
        if self.missing.is_none() {
            let command = Command::Commit {
                place,
                message,
                is_confirmed,
            };
            self.outbox.send(command, cx);
        }
        cx.notify();
    }

    pub(super) fn bands(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let trouble = match &self.model.trouble {
            None => Vec::new(),
            Some(CommitTrouble::LooksSecret {
                values,
                lines_of_the_message,
                too_large,
            }) => self
                .secrets(values, lines_of_the_message, too_large, cx)
                .into_iter()
                .collect(),
            Some(CommitTrouble::Hook { name, output }) => vec![Self::hook(name, output, cx)],
            Some(CommitTrouble::HeadMoved { commit, index }) => {
                let behind = index.as_deref();
                let behind = behind.map(|index| problem_band(("git-problem", 0_usize), index, cx));
                let moved = Self::head_moved(commit, cx);
                [moved].into_iter().chain(behind).collect()
            }
            Some(CommitTrouble::Problems(problems)) => {
                let problems = problems.iter().enumerate();
                problems
                    .map(|(index, problem)| problem_band(("git-problem", index), problem, cx))
                    .collect()
            }
        };
        let waiting = self.model.unfinished.map(|what| {
            let (title, text) = unfinished(what);
            let about = about(&text, cx);
            band("unfinished", Tone::Look, &title, about, Vec::new(), cx)
        });
        let late = self.model.is_late.then(|| {
            let about = about(&Msg::GitLateAbout, cx);
            let again = vec![self.read_again(cx)];
            band("late-changes", Tone::Look, &Msg::GitLate, about, again, cx)
        });
        (trouble.into_iter()).chain(waiting).chain(late).collect()
    }

    fn secrets(
        &self,
        values: &[LooksSecret],
        in_message: &[usize],
        too_large: &[FilePath],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (title, text, go) = match title_of_the_secrets(values, in_message.len()) {
            Some(title) if in_message.is_empty() => {
                (title, Msg::GitLooksSecretAbout, Msg::GitCommitAnyway)
            }
            Some(title) => (title, Msg::GitLooksSecretAbout, Msg::GitCommitUnchecked),
            None => (
                title_of_the_large_files(too_large)?,
                Msg::GitTooLargeToCheckAbout,
                Msg::GitCommitUnchecked,
            ),
        };
        let anyway = Button::new("commit-anyway", go.text(cx))
            .on_click(cx.listener(|screen, _, window, cx| screen.commit(true, window, cx)));
        let file = values
            .iter()
            .find(|value| value.can_be_opened)
            .map(|value| value.file.clone());
        let open = file.map(|file| {
            Button::new("open-environment", Msg::GitOpenEnvironment.text(cx)).on_click(cx.listener(
                move |screen, _, _, cx| {
                    let file = file.clone();
                    screen
                        .outbox
                        .send(Command::OpenChangedEnvironment(file), cx);
                },
            ))
        });
        let list = (values.len() + in_message.len() + too_large.len() > 1).then(|| {
            let not_checked = without_word_ends(&Msg::GitNotChecked.text(cx));
            let values = values.iter().map(|value| place_line(value, cx));
            let in_message = in_message.iter().map(|line| line_of_the_message(*line, cx));
            let files = too_large
                .iter()
                .map(|file| format!("{}: {not_checked}", as_written(file.as_str())));
            let lines: Vec<String> = values.chain(in_message).chain(files).collect();
            output("secret-places", &lines.join("\n"), cx)
        });
        let about = div().children(list).child(about(&text, cx));
        let actions = open.into_iter().chain([anyway]).collect();
        let band = band("looks-secret", Tone::Look, &title, about, actions, cx);
        Some(band)
    }

    fn hook(name: &SharedString, text: &SharedString, cx: &App) -> AnyElement {
        let title = Msg::GitHook {
            name: name.to_string(),
        };
        let has_text = !text.trim().is_empty();
        let about = div()
            .children(has_text.then(|| output("hook-output", text, cx)))
            .child(about(&Msg::GitHookAbout, cx));
        band("hook", Tone::Stop, &title, about, Vec::new(), cx)
    }

    fn head_moved(commit: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let title = Msg::GitHeadMoved {
            commit: commit.to_string(),
        };
        let about = about(&Msg::GitHeadMovedAbout, cx);
        let graph = vec![Self::graph_button(cx)];
        band("head-moved", Tone::Look, &title, about, graph, cx)
    }

    pub(super) fn commit_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let model = &self.model;
        let is_committing = self.is_committing();
        let branch = match &model.place {
            Some(place) => branch_name(&place.branch, cx),
            None => branch_name(&BranchKey::NoGit, cx),
        };
        let to = Msg::GitToBranch {
            count: digits(model.files.total(Side::Staged) as u64),
            branch: branch.to_string(),
        };
        let left_out = (model.left_out > 0).then(|| Msg::GitLeftOut {
            count: digits(model.left_out as u64),
        });
        let missing = self.missing.map(|missing| match missing {
            Missing::Message => Msg::GitMessageMissing,
            Missing::StagedFile => Msg::GitNothingStaged,
        });
        let label = Msg::GitMessage.text(cx);
        let is_slow = matches!(model.work, Some(GitWork::Committing { is_slow: true }));
        let stop = is_slow.then(|| {
            Button::new("stop-commit", Msg::GitStop.text(cx)).on_click(cx.listener(
                |screen, _, _, cx| {
                    screen.outbox.send(Command::StopGit, cx);
                },
            ))
        });
        let go = if is_committing {
            Msg::GitCommitting
        } else {
            Msg::GitCommit
        };
        let commit = Button::new("commit-changes", go.text(cx))
            .primary()
            .disabled(model.unfinished.is_some())
            .working(is_committing)
            .min_w(px(104.))
            .on_click(cx.listener(|screen, _, window, cx| screen.commit(false, window, cx)));
        div()
            .id("commit-bar")
            .role(Role::Form)
            .named(label.clone())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(7.))
            .px(px(16.))
            .pt(px(12.))
            .pb(px(14.))
            .border_t_1()
            .border_color(tokens.line)
            .bg(tokens.sunk)
            .child(
                words(label.clone())
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.muted),
            )
            .child(
                TextArea::new("commit-message", label, &self.message)
                    .wrong(self.missing == Some(Missing::Message))
                    .disabled(is_committing),
            )
            .children(missing.map(|missing| {
                let text = missing.text(cx);
                div()
                    .id("commit-missing")
                    .test_support()
                    .role(Role::Alert)
                    .named(text.clone())
                    .text_color(tokens.red)
                    .child(words(text))
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(rich_on_muted(&to, cx).min_w_0().truncate())
                    .children(left_out.map(|text| {
                        words(text.text(cx))
                            .min_w_0()
                            .truncate()
                            .text_color(tokens.muted)
                    }))
                    .child(div().flex_1())
                    .child(
                        code("⌘↩")
                            .flex_none()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tokens.muted),
                    )
                    .children(stop)
                    .child(commit),
            )
            .into_any_element()
    }
}
