use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{VirtualListScrollHandle, v_virtual_list};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, FocusHandle, FontWeight, HighlightStyle, KeyDownEvent, Pixels,
    Rgba, Role, ScrollStrategy, SharedString, Size, Stateful, StrikethroughStyle, StyledText,
    Window, div, px, relative, size,
};
use pirap_components::{Named as _, Press, code, dot, focus_ring, styled, tip, words};
use pirap_domain::FilesLayout;
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use crate::screens::git::model::{
    ChangeKind, ChangedFile, ChangedFiles, FileChoice, FileRow, Folded, GitPlace, RowKey, RowKind,
    Side, file_rows, nearest_row, parent_of,
};
use crate::shared::{Command, Outbox, as_written};

const ROW: f32 = 26.;
const ABOVE_A_SIDE: f32 = 6.;
const ABOVE_THE_DRAFTS: f32 = 12.;
const LEFT: f32 = 8.;
const LEFT_IN_A_TREE: f32 = 26.;
const INDENT: f32 = 14.;
const GUIDE: f32 = 15.;
const LETTER_WIDTH: f32 = 26.;

type Frame = Stateful<Div>;

pub struct FileList {
    outbox: Outbox,
    place: Option<GitPlace>,
    files: ChangedFiles,
    drafts: usize,
    layout: FilesLayout,
    folded: Folded,
    rows: Vec<FileRow>,
    sizes: Rc<Vec<Size<Pixels>>>,
    cursor: Option<RowKey>,
    opened: Option<FileChoice>,
    list: FocusHandle,
    scroll: VirtualListScrollHandle,
}

struct Mover {
    side: Side,
    spoken: Msg,
    hint: Msg,
    is_shown: bool,
}

impl FileList {
    pub fn new(outbox: Outbox, layout: FilesLayout, cx: &mut Context<Self>) -> Self {
        Self {
            outbox,
            place: None,
            files: ChangedFiles::default(),
            drafts: 0,
            layout,
            folded: Folded::new(),
            rows: Vec::new(),
            sizes: Rc::default(),
            cursor: None,
            opened: None,
            list: cx.focus_handle().tab_stop(true),
            scroll: VirtualListScrollHandle::new(),
        }
    }

    pub fn layout(&self) -> FilesLayout {
        self.layout
    }

    pub fn opened(&self) -> Option<&FileChoice> {
        self.opened.as_ref()
    }

    pub fn set_layout(&mut self, layout: FilesLayout, cx: &mut Context<Self>) {
        if self.layout != layout {
            self.layout = layout;
            self.lay_out(cx);
            if let Some(row) = self.cursor_row() {
                self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
            }
        }
    }

    pub fn set(
        &mut self,
        place: Option<GitPlace>,
        files: ChangedFiles,
        drafts: usize,
        cx: &mut Context<Self>,
    ) {
        if self.place != place {
            self.place = place;
            self.folded.clear();
            self.cursor = None;
            self.opened = None;
            self.scroll = VirtualListScrollHandle::new();
        }
        if self.files != files || self.drafts != drafts {
            self.files = files;
            self.drafts = drafts;
            self.follow_the_opened_file(cx);
        }
        self.lay_out(cx);
    }

    fn follow_the_opened_file(&mut self, cx: &mut Context<Self>) {
        let files = &self.files;
        let is_gone = |choice: &mut FileChoice| files.find(choice.side, &choice.path).is_none();
        let Some(FileChoice { side, path }) = self.opened.take_if(is_gone) else {
            return;
        };
        let side = side.other();
        if self.files.find(side, &path).is_some() {
            self.show(FileChoice { side, path }, cx);
        }
    }

    fn lay_out(&mut self, cx: &mut Context<Self>) {
        let rows = file_rows(&self.files, self.drafts, self.layout, &self.folded);
        let before = std::mem::replace(&mut self.rows, rows);
        let kept = self.cursor.take();
        self.cursor = kept.and_then(|key| nearest_row(&key, &before, &self.rows));
        let height = |(index, row): (usize, &FileRow)| ROW + room_above(index, row);
        let heights = self.rows.iter().enumerate().map(height);
        self.sizes = Rc::new(heights.map(|height| size(px(0.), px(height))).collect());
        cx.notify();
    }

    fn show(&mut self, choice: FileChoice, cx: &mut Context<Self>) {
        self.opened = Some(choice.clone());
        if let Some(place) = self.place.clone() {
            self.outbox.send(Command::ShowChange { place, choice }, cx);
        }
    }

    pub fn open(&mut self, choice: FileChoice, cx: &mut Context<Self>) {
        self.cursor = Some(RowKey::File(choice.side, choice.path.clone()));
        self.show(choice, cx);
        cx.notify();
    }

    fn act_on(&mut self, key: &RowKey, cx: &mut Context<Self>) {
        self.cursor = Some(key.clone());
        match key {
            RowKey::Side(_) | RowKey::More(_) => {}
            RowKey::Folder(side, folder) => {
                let folder = (*side, folder.clone());
                if !self.folded.remove(&folder) {
                    self.folded.insert(folder);
                }
                self.lay_out(cx);
            }
            RowKey::File(side, path) => {
                let choice = FileChoice {
                    side: *side,
                    path: path.clone(),
                };
                self.show(choice, cx);
            }
            RowKey::Drafts => self.outbox.send(Command::OpenDraft, cx),
        }
        cx.notify();
    }

    fn move_files(&mut self, key: &RowKey, cx: &mut Context<Self>) {
        let (from, files) = match key {
            RowKey::Side(side) => (*side, self.files.paths(*side)),
            RowKey::Folder(side, folder) => (*side, self.files.paths_in(*side, folder)),
            RowKey::File(side, path) => (*side, vec![path.clone()]),
            RowKey::More(_) | RowKey::Drafts => return,
        };
        if let Some(place) = self.place.clone().filter(|_| !files.is_empty()) {
            let command = Command::MoveFiles { place, from, files };
            self.outbox.send(command, cx);
        }
    }

    fn cursor_row(&self) -> Option<usize> {
        let key = self.cursor.as_ref()?;
        self.rows.iter().position(|row| row.key == *key)
    }

    fn step(&mut self, key: &str, now: Option<usize>, cx: &mut Context<Self>) -> Option<usize> {
        let last = self.rows.len().checked_sub(1)?;
        let Some(now) = now else {
            return match key {
                "home" | "down" => Some(0),
                "end" | "up" => Some(last),
                _ => None,
            };
        };
        let is_open = match self.rows[now].kind {
            RowKind::Folder { is_open, .. } => Some(is_open),
            RowKind::Side { .. }
            | RowKind::File { .. }
            | RowKind::More { .. }
            | RowKind::Drafts { .. } => None,
        };
        match (key, is_open) {
            ("home", _) => Some(0),
            ("end", _) => Some(last),
            ("down", _) | ("right", Some(true)) => Some((now + 1).min(last)),
            ("up", _) => Some(now.saturating_sub(1)),
            ("left", Some(true)) | ("right", Some(false)) => {
                let folder = self.rows[now].key.clone();
                self.act_on(&folder, cx);
                Some(now)
            }
            ("left", _) => Some(parent_of(&self.rows, now).unwrap_or(now)),
            ("right", None) => Some(now),
            _ => None,
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let pressed = &event.keystroke;
        let held = pressed.modifiers;
        if held.platform || held.control || held.alt {
            return;
        }
        let now = self.cursor_row();
        if let ("enter" | "space", Some(now)) = (pressed.key.as_str(), now) {
            let row = self.rows[now].key.clone();
            if held.shift {
                self.move_files(&row, cx);
            } else {
                self.act_on(&row, cx);
            }
            cx.stop_propagation();
            return;
        }
        if let Some(next) = self.step(&pressed.key, now, cx) {
            self.cursor = self.rows.get(next).map(|row| row.key.clone());
            self.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn mover(&self, index: usize, mover: Mover, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let icon = match mover.side {
            Side::Staged => Icon::Unstage,
            Side::Unstaged => Icon::Stage,
        };
        let key = self.rows[index].key.clone();
        Press::new(("move", index), mover.spoken.text(cx))
            .radius(5.)
            .leaves_the_focus()
            .flex_none()
            .size(px(22.))
            .when(!mover.is_shown, |button| {
                button
                    .opacity(0.)
                    .group_hover(row_group(index), |style| style.opacity(1.))
            })
            .hover(|style| style.bg(tokens.tint))
            .tooltip(tip(format!("{} ⇧↩", mover.hint.text(cx))))
            .on_click(cx.listener(move |list, _, _, cx| {
                cx.stop_propagation();
                list.move_files(&key, cx);
            }))
            .child(icon.sized(14.).text_color(tokens.muted))
            .into_any_element()
    }

    fn row(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let row = &self.rows[index];
        let is_under_the_cursor = self.cursor.as_ref() == Some(&row.key);
        let has_focus = is_under_the_cursor && self.list.is_focused(window);
        let ring = is_under_the_cursor
            .then(|| focus_ring(&self.list, 6., -2., window, cx))
            .flatten();
        let role = match (&row.key, self.layout) {
            (RowKey::Side(_), _) => Role::Group,
            (_, FilesLayout::Tree) => Role::TreeItem,
            (_, FilesLayout::List) => Role::ListItem,
        };
        let frame = div()
            .id(("file-row", index))
            .group(row_group(index))
            .role(role)
            .aria_position_in_set(index + 1)
            .aria_size_of_set(self.rows.len())
            .aria_level(row.level + 1)
            .when(has_focus, |frame| frame.aria_active_descendant())
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(px(ROW))
            .rounded(px(6.))
            .children((0..row.level).map(|level| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(GUIDE + INDENT * level as f32))
                    .w(px(1.))
                    .bg(tokens.line)
            }))
            .when(
                !matches!(row.key, RowKey::Side(_) | RowKey::More(_)),
                |frame| {
                    let key = row.key.clone();
                    frame
                        .cursor_pointer()
                        .on_click(cx.listener(move |list, _, _, cx| list.act_on(&key, cx)))
                },
            );
        let frame = match (&row.kind, &row.key) {
            (RowKind::Side { files }, RowKey::Side(side)) => {
                self.side_row(frame, index, *side, *files, has_focus, cx)
            }
            (RowKind::Folder { is_open, .. }, RowKey::Folder(side, folder)) => {
                let mover = Mover {
                    side: *side,
                    spoken: move_one(*side, as_written(folder)),
                    hint: move_it(*side),
                    is_shown: has_focus,
                };
                let mover = self.mover(index, mover, cx);
                folder_row(frame.aria_expanded(*is_open), row, mover, cx)
            }
            (RowKind::File { index: file }, RowKey::File(side, _)) => {
                let file = &self.files.of(*side)[*file];
                self.file_row(frame, index, *side, file, has_focus, cx)
            }
            (RowKind::Drafts { count }, _) => drafts_row(frame, *count, cx),
            (RowKind::More { files }, _) => more_row(frame, *files, cx),
            (RowKind::Side { .. } | RowKind::Folder { .. } | RowKind::File { .. }, _) => frame,
        };
        div()
            .w_full()
            .pt(px(room_above(index, row)))
            .child(frame.children(ring).test_support())
            .into_any_element()
    }

    fn side_row(
        &self,
        frame: Frame,
        index: usize,
        side: Side,
        files: usize,
        has_focus: bool,
        cx: &mut Context<Self>,
    ) -> Frame {
        let tokens = tokens(cx);
        let name = side.name().text(cx);
        let count = digits(files as u64);
        let spoken = Msg::GitGroup {
            name: name.to_string(),
            count: count.clone(),
        };
        let all = match side {
            Side::Staged => Msg::GitUnstageAll,
            Side::Unstaged => Msg::GitStageAll,
        };
        let mover = Mover {
            side,
            spoken: all.clone(),
            hint: all,
            is_shown: has_focus,
        };
        frame
            .named(spoken.text(cx))
            .pl(px(LEFT))
            .child(
                words(name)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.muted),
            )
            .children((files > 0).then(|| self.mover(index, mover, cx)))
            .child(last_slot(count, tokens.muted))
    }

    fn file_row(
        &self,
        frame: Frame,
        index: usize,
        side: Side,
        file: &ChangedFile,
        has_focus: bool,
        cx: &mut Context<Self>,
    ) -> Frame {
        let tokens = tokens(cx);
        let is_in_a_tree = self.layout == FilesLayout::Tree;
        let opened = self.opened.as_ref();
        let is_opened =
            opened.is_some_and(|opened| opened.side == side && opened.path == file.path);
        let mover = Mover {
            side,
            spoken: move_one(side, as_written(file.path.name())),
            hint: move_it(side),
            is_shown: is_opened || has_focus,
        };
        let kind = file.kind.name().text(cx);
        let left = if is_in_a_tree { LEFT_IN_A_TREE } else { LEFT };
        let indent = INDENT * self.rows[index].level as f32;
        let folder = (!is_in_a_tree).then(|| {
            words(as_written(file.path.folder()))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(11.5))
                .text_color(tokens.muted)
        });
        let name = div()
            .id(("file-name", index))
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(px(7.))
            .tooltip(tip(full_name(file)))
            .child(file_name(file, is_in_a_tree, cx))
            .children(folder);
        let letter = div()
            .id(("file-letter", index))
            .flex_none()
            .tooltip(tip(kind.clone()))
            .child(last_slot(file.kind.letter(), ink_of(file.kind, cx)));
        frame
            .named(spoken_file(file, &kind))
            .aria_selected(is_opened)
            .pl(px(left + indent))
            .map(|frame| {
                if is_opened {
                    frame.bg(tokens.opened)
                } else {
                    frame.hover(|style| style.bg(tokens.hover))
                }
            })
            .child(name)
            .child(self.mover(index, mover, cx))
            .child(letter)
    }
}

fn folder_row(frame: Frame, row: &FileRow, mover: AnyElement, cx: &App) -> Frame {
    let RowKind::Folder {
        name,
        files,
        is_open,
    } = &row.kind
    else {
        return frame;
    };
    let tokens = tokens(cx);
    let (chevron, count) = if *is_open {
        (Icon::Chevron, String::new())
    } else {
        (Icon::ChevronRight, digits(*files as u64))
    };
    let shown = as_written(name);
    frame
        .named(shown.clone())
        .pl(px(LEFT + INDENT * row.level as f32))
        .hover(|style| style.bg(tokens.hover))
        .child(chevron.sized(14.).text_color(tokens.muted))
        .child(words(shown).flex_1().min_w_0().ml(px(4.)).truncate())
        .child(mover)
        .child(last_slot(count, tokens.muted))
}

fn more_row(frame: Stateful<Div>, count: usize, cx: &App) -> Stateful<Div> {
    let text = Msg::GitMoreFiles {
        count: digits(count as u64),
    };
    let text = text.text(cx);
    frame
        .named(text.clone())
        .px(px(LEFT))
        .tooltip(tip(text.clone()))
        .child(
            words(text)
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(tokens(cx).muted),
        )
}

fn drafts_row(frame: Frame, count: usize, cx: &App) -> Frame {
    let tokens = tokens(cx);
    let text = Msg::GitDrafts {
        count: digits(count as u64),
    };
    let text = text.text(cx);
    frame
        .named(text.clone())
        .px(px(LEFT))
        .gap(px(8.))
        .hover(|style| style.bg(tokens.hover))
        .child(dot(cx))
        .child(
            words(text)
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(tokens.muted),
        )
}

fn room_above(index: usize, row: &FileRow) -> f32 {
    match row.kind {
        RowKind::Side { .. } if index > 0 => ABOVE_A_SIDE,
        RowKind::Drafts { .. } if index > 0 => ABOVE_THE_DRAFTS,
        RowKind::Side { .. }
        | RowKind::Folder { .. }
        | RowKind::File { .. }
        | RowKind::More { .. }
        | RowKind::Drafts { .. } => 0.,
    }
}

fn row_group(index: usize) -> SharedString {
    format!("file-row-{index}").into()
}

fn move_it(side: Side) -> Msg {
    match side {
        Side::Staged => Msg::GitUnstage,
        Side::Unstaged => Msg::GitStage,
    }
}

fn move_one(side: Side, name: SharedString) -> Msg {
    let name = name.to_string();
    match side {
        Side::Staged => Msg::GitUnstageOne { name },
        Side::Unstaged => Msg::GitStageOne { name },
    }
}

fn ink_of(kind: ChangeKind, cx: &App) -> Rgba {
    let tokens = tokens(cx);
    match kind {
        ChangeKind::Added => tokens.accent,
        ChangeKind::Deleted | ChangeKind::Conflicted => tokens.red,
        ChangeKind::Modified
        | ChangeKind::MaybeModified
        | ChangeKind::Renamed
        | ChangeKind::TypeChanged => tokens.muted,
    }
}

fn last_slot(text: impl Into<SharedString>, ink: Rgba) -> impl IntoElement {
    code(text)
        .flex_none()
        .w(px(LETTER_WIDTH))
        .text_center()
        .text_size(px(12.))
        .line_height(relative(1.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink)
}

fn spoken_file(file: &ChangedFile, kind: &str) -> SharedString {
    let name = as_written(file.path.name());
    match file.path.folder() {
        "" => format!("{name}, {kind}").into(),
        folder => format!("{name}, {}, {kind}", as_written(folder)).into(),
    }
}

fn full_name(file: &ChangedFile) -> SharedString {
    let path = as_written(file.path.as_str());
    match &file.renamed_from {
        Some(from) => format!("{} → {path}", as_written(from.as_str())).into(),
        None => path,
    }
}

fn file_name(file: &ChangedFile, is_in_a_tree: bool, cx: &App) -> impl IntoElement {
    let name = as_written(file.path.name());
    let text = if file.kind == ChangeKind::Deleted {
        let line = StrikethroughStyle {
            thickness: px(1.),
            color: Some(tokens(cx).muted.into()),
        };
        let style = HighlightStyle {
            strikethrough: Some(line),
            ..HighlightStyle::default()
        };
        let struck = StyledText::new(name.clone()).with_highlights([(0..name.len(), style)]);
        styled(struck, name)
    } else {
        words(name)
    };
    let text = text.min_w_0().truncate();
    if is_in_a_tree {
        text.flex_1()
    } else {
        text.flex_none().max_w(relative(0.72))
    }
}

impl Render for FileList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let role = match self.layout {
            FilesLayout::List => Role::List,
            FilesLayout::Tree => Role::Tree,
        };
        let ring = match self.cursor {
            Some(_) => None,
            None => focus_ring(&self.list, 6., -2., window, cx),
        };
        div()
            .id("changed-files")
            .test_support()
            .role(role)
            .named(Msg::GitFiles.text(cx))
            .track_focus(&self.list)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .size_full()
            .child(
                v_virtual_list(
                    cx.entity(),
                    "changed-file-rows",
                    self.sizes.clone(),
                    |list: &mut Self, range: Range<usize>, window, cx| {
                        range
                            .filter(|index| *index < list.rows.len())
                            .map(|index| list.row(index, window, cx))
                            .collect::<Vec<_>>()
                    },
                )
                .track_scroll(&self.scroll),
            )
            .children(ring.map(|ring| ring.id("changed-files-ring").test_support()))
    }
}
