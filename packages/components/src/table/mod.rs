use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Role, SharedString, Stateful, div, px, relative};
use pirap_themes::tokens;

use crate::Named as _;
use crate::words;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Track {
    Fixed(f32),
    Share(f32),
}

#[derive(Debug, Clone, Copy)]
pub struct Columns<const N: usize> {
    pub tracks: [Track; N],
    pub padding: f32,
    pub gap: f32,
}

impl<const N: usize> Columns<N> {
    pub fn cell(&self, column: usize) -> Div {
        let cell = div()
            .flex()
            .items_center()
            .min_w_0()
            .overflow_hidden()
            .h_full();
        match self.tracks[column] {
            Track::Fixed(width) => cell.w(px(width)).flex_none(),
            Track::Share(share) => {
                let mut cell = cell.flex_basis(relative(0.));
                cell.style().flex_grow = Some(share);
                cell.style().flex_shrink = Some(1.);
                cell
            }
        }
    }

    pub fn row(&self) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .px(px(self.padding))
            .gap(px(self.gap))
    }

    pub fn header(&self, labels: [SharedString; N], height: f32, cx: &App) -> Stateful<Div> {
        let tokens = tokens(cx);
        self.row()
            .id("table-header")
            .role(Role::Row)
            .h(px(height))
            .border_b_1()
            .border_color(tokens.line)
            .bg(tokens.sunk)
            .text_color(tokens.muted)
            .text_size(px(12.))
            .children(labels.into_iter().enumerate().map(|(column, label)| {
                self.cell(column)
                    .id(("column", column))
                    .role(Role::ColumnHeader)
                    .named(label.clone())
                    .child(words(label).truncate())
            }))
    }
}
