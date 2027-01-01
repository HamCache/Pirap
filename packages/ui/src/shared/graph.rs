use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, FontWeight, Hsla, PathBuilder, Pixels, Point, Rgba, Role,
    SharedString, Window, canvas, div, fill, point, px, relative, size,
};
use pirap_components::{Named as _, code, words};
use pirap_domain::graph::{GraphRow, Lanes};
use pirap_domain::{CommitId, CommitInfo, RefLabel, Timestamp};
use pirap_text::Moment;
use pirap_themes::{Tokens, tokens};

pub(crate) const ROW: f32 = 36.;
const FIRST_LANE: f32 = 16.;
const LANE_GAP: f32 = 17.;
const LANES_SHOWN: usize = 8;
const FAINT: f32 = 0.22;
const RADIUS: f32 = 5.5;
const DASH: f32 = 3.;
const DASH_STEP: f32 = 7.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GraphPlace {
    Panel,
    Screen,
}

impl GraphPlace {
    fn gap(self) -> f32 {
        match self {
            Self::Panel => 8.,
            Self::Screen => 10.,
        }
    }

    fn age_width(self) -> f32 {
        match self {
            Self::Panel => 78.,
            Self::Screen => 82.,
        }
    }

    fn head_radius(self) -> f32 {
        match self {
            Self::Panel => 7.,
            Self::Screen => RADIUS,
        }
    }

    fn paper(self, tokens: &Tokens) -> Rgba {
        match self {
            Self::Panel => tokens.popover,
            Self::Screen => tokens.panel,
        }
    }
}

pub(crate) struct Lit {
    commits: Vec<bool>,
    above: Vec<HashSet<usize>>,
    below: Vec<HashSet<usize>>,
}

impl Lit {
    fn from(
        start: Option<&CommitId>,
        commits: &[Arc<CommitInfo>],
        graph: &[Arc<GraphRow>],
    ) -> Self {
        let mut wanted: HashSet<&CommitId> = start.into_iter().collect();
        let mut lanes = HashSet::new();
        let mut lit = Self {
            commits: Vec::with_capacity(commits.len()),
            above: Vec::with_capacity(commits.len()),
            below: Vec::with_capacity(commits.len()),
        };
        for (commit, row) in commits.iter().zip(graph) {
            let is_lit = wanted.contains(&commit.id);
            lit.above.push(lanes.clone());
            lanes.remove(&row.lane);
            if is_lit {
                wanted.extend(&commit.parents);
                lanes.extend(&row.to_parents);
            }
            lit.commits.push(is_lit);
            lit.below.push(lanes.clone());
        }
        lit
    }
}

pub(crate) struct Graph<'a> {
    pub place: GraphPlace,
    pub commits: &'a [Arc<CommitInfo>],
    pub rows: &'a [Arc<GraphRow>],
    pub head: Option<CommitId>,
    pub now: Timestamp,
}

pub(crate) struct Drawn {
    pub start: Option<CommitId>,
    pub lit: usize,
    pub rows: Rc<Rows>,
}

impl Drawn {
    pub fn new(start: Option<CommitId>, graph: Graph<'_>) -> Self {
        let lit = Lit::from(start.as_ref(), graph.commits, graph.rows);
        let widths = graph.rows.iter().map(|row| row.width());
        let rows = Rows {
            place: graph.place,
            lanes: widths.max().unwrap_or(1).clamp(4, LANES_SHOWN),
            commits: graph.commits.into(),
            graph: graph.rows.into(),
            lit,
            head: graph.head,
            now: graph.now,
            unfinished: None,
        };
        Self {
            start,
            lit: rows.lit.commits.iter().filter(|lit| **lit).count(),
            rows: Rc::new(rows),
        }
    }

    pub fn above_the_head(start: Option<CommitId>, graph: Graph<'_>) -> Self {
        let Some(head) = graph.head.clone() else {
            return Self::new(start, graph);
        };
        let unfinished = CommitInfo {
            parents: vec![head.clone()],
            id: head.clone(),
            author: String::new(),
            committed_at: graph.now,
            summary: String::new(),
            refs: Vec::new(),
        };
        let mut lanes = Lanes::default();
        lanes.place(&[unfinished]);
        let placed: Vec<Arc<GraphRow>> = (graph.commits.iter())
            .flat_map(|commit| lanes.place(std::slice::from_ref(&**commit)))
            .map(Arc::new)
            .collect();
        let head_row = graph.commits.iter().position(|commit| commit.id == head);
        let mut drawn = Self::new(
            start,
            Graph {
                rows: &placed,
                ..graph
            },
        );
        let last = head_row.unwrap_or(placed.len());
        if let Some(rows) = Rc::get_mut(&mut drawn.rows) {
            rows.unfinished = Some(0..last + 1);
        }
        drawn
    }
}

pub(crate) struct Rows {
    place: GraphPlace,
    commits: Rc<[Arc<CommitInfo>]>,
    graph: Rc<[Arc<GraphRow>]>,
    lit: Lit,
    head: Option<CommitId>,
    lanes: usize,
    now: Timestamp,
    unfinished: Option<Range<usize>>,
}

fn lane_color(lane: usize, tokens: &Tokens) -> Rgba {
    [tokens.accent, tokens.amber, tokens.green, tokens.violet][lane % 4]
}

impl Rows {
    pub fn left(&self) -> f32 {
        FIRST_LANE + LANE_GAP * self.lanes as f32
    }

    #[cfg(test)]
    pub fn leads_to_the_work(&self) -> bool {
        self.unfinished.is_some()
    }

    pub fn row(&self, index: usize, cx: &App) -> AnyElement {
        let tokens = tokens(cx);
        let (commit, row) = (&self.commits[index], &self.graph[index]);
        let is_lit = self.lit.commits[index];
        let is_head = self.head.as_ref() == Some(&commit.id);
        let age = Moment::new(commit.committed_at, cx)
            .age(&Moment::new(self.now, cx))
            .text(cx);
        let names: Vec<SharedString> = commit
            .refs
            .iter()
            .filter_map(|label| match label {
                RefLabel::Head => None,
                RefLabel::Branch(name) | RefLabel::Remote(name) => Some(name.to_string().into()),
                RefLabel::Tag(name) => Some(name.clone().into()),
            })
            .collect();
        let author = (self.place == GraphPlace::Screen).then(|| commit.author.clone());
        let label = format!(
            "{} {} {} {} {age}",
            names.join(", "),
            commit.summary,
            author.as_deref().unwrap_or_default(),
            commit.id.short()
        );
        let color = lane_color(row.lane, tokens);
        div()
            .id(("commit", index))
            .role(Role::ListItem)
            .named(SharedString::from(label.trim().to_owned()))
            .relative()
            .flex()
            .items_center()
            .gap(px(self.place.gap()))
            .w_full()
            .h(px(ROW))
            .pl(px(self.left()))
            .pr(px(16.))
            .hover(|style| style.bg(tokens.sunk))
            .when(!is_lit, |line| line.text_color(tokens.muted))
            .child(self.drawing(index, is_head, tokens))
            .children(names.into_iter().take(3).map(|name| {
                words(name)
                    .flex_none()
                    .max_w(px(150.))
                    .truncate()
                    .px(px(8.))
                    .py(px(1.))
                    .rounded_full()
                    .border(px(1.5))
                    .border_color(color)
                    .text_color(color)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
            }))
            .child(words(commit.summary.clone()).flex_1().min_w_0().truncate())
            .children(author.map(|author| {
                code(author)
                    .flex_none()
                    .max_w(px(160.))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(tokens.muted)
            }))
            .child(
                code(commit.id.short().to_owned())
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(tokens.muted),
            )
            .child(
                words(age)
                    .flex_none()
                    .min_w(px(self.place.age_width()))
                    .text_right()
                    .text_size(px(12.))
                    .line_height(relative(1.5))
                    .text_color(tokens.muted),
            )
            .into_any_element()
    }

    fn drawing(&self, index: usize, is_head: bool, tokens: &'static Tokens) -> impl IntoElement {
        let row = self.graph[index].clone();
        let (above, below) = (self.lit.above[index].clone(), self.lit.below[index].clone());
        let is_lit = self.lit.commits[index];
        let most = self.lanes;
        let place = self.place;
        let waits_for_the_head = self
            .unfinished
            .as_ref()
            .is_some_and(|rows| rows.contains(&index));
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let ink = |lane: usize, is_lit: bool| -> Hsla {
                    let color = Hsla::from(lane_color(lane, tokens));
                    if is_lit { color } else { color.opacity(FAINT) }
                };
                let x = |lane: usize| {
                    bounds.left() + px(FIRST_LANE + LANE_GAP * lane.min(most - 1) as f32)
                };
                let middle = bounds.top() + px(ROW / 2.);
                let start = ROW / 2. + ROW * index as f32;
                for &lane in &row.passing {
                    if waits_for_the_head && lane == 0 {
                        dashes(
                            x(lane),
                            bounds.top(),
                            bounds.bottom(),
                            start,
                            tokens,
                            window,
                        );
                    } else {
                        let color = ink(lane, above.contains(&lane));
                        line(x(lane), bounds.top(), bounds.bottom(), color, window);
                    }
                }
                if row.has_line_above {
                    if waits_for_the_head && is_head {
                        dashes(x(row.lane), bounds.top(), middle, start, tokens, window);
                    } else {
                        let color = ink(row.lane, above.contains(&row.lane));
                        line(x(row.lane), bounds.top(), middle, color, window);
                    }
                }
                for &lane in &row.to_parents {
                    let color = ink(row.lane.max(lane), is_lit && below.contains(&lane));
                    let from = point(x(row.lane), middle);
                    let to = point(x(lane), bounds.bottom());
                    curve(from, to, color, window);
                }
                let center = point(x(row.lane), middle);
                let radius = if is_head { place.head_radius() } else { RADIUS };
                dot(center, radius + 1., place.paper(tokens).into(), window);
                let color = if is_lit {
                    lane_color(row.lane, tokens)
                } else {
                    tokens.muted
                };
                dot(center, radius - 1., color.into(), window);
            },
        )
        .absolute()
        .inset_0()
    }
}

pub(crate) fn unfinished_dot(tokens: &'static Tokens) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let center = point(bounds.left() + px(FIRST_LANE), bounds.top() + px(ROW / 2.));
            dashes(center.x, center.y, bounds.bottom(), 0., tokens, window);
            dot(center, RADIUS + 1., tokens.panel.into(), window);
            let mut path = PathBuilder::stroke(px(2.)).dash_array(&[px(DASH), px(DASH)]);
            let radii = point(px(RADIUS), px(RADIUS));
            let (left, right) = (px(-RADIUS), px(RADIUS));
            path.move_to(center + point(right, px(0.)));
            path.arc_to(radii, px(0.), false, true, center + point(left, px(0.)));
            path.arc_to(radii, px(0.), false, true, center + point(right, px(0.)));
            if let Ok(path) = path.build() {
                window.paint_path(path, tokens.muted);
            }
        },
    )
    .absolute()
    .inset_0()
}

fn dashes(
    x: Pixels,
    top: Pixels,
    bottom: Pixels,
    drawn_before: f32,
    tokens: &Tokens,
    window: &mut Window,
) {
    let mut next = -(drawn_before % DASH_STEP);
    while px(next) < bottom - top {
        let from = (top + px(next)).max(top);
        let to = (top + px(next + DASH)).min(bottom);
        if from < to {
            line(x, from, to, tokens.muted.into(), window);
        }
        next += DASH_STEP;
    }
}

fn line(x: Pixels, top: Pixels, bottom: Pixels, color: Hsla, window: &mut Window) {
    let bounds = Bounds::new(point(x - px(1.), top), size(px(2.), bottom - top));
    window.paint_quad(fill(bounds, color));
}

fn curve(from: Point<Pixels>, to: Point<Pixels>, color: Hsla, window: &mut Window) {
    if from.x == to.x {
        line(from.x, from.y, to.y, color, window);
        return;
    }
    let mut path = PathBuilder::stroke(px(2.));
    let half = (to.y - from.y) * 0.5;
    path.move_to(from);
    path.cubic_bezier_to(to, point(from.x, from.y + half), point(to.x, to.y - half));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn dot(center: Point<Pixels>, radius: f32, color: Hsla, window: &mut Window) {
    let corner = point(center.x - px(radius), center.y - px(radius));
    let bounds = Bounds::new(corner, size(px(radius * 2.), px(radius * 2.)));
    window.paint_quad(fill(bounds, color).corner_radii(px(radius)));
}
