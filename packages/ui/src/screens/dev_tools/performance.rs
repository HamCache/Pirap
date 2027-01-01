use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, PathBuilder, Role, SharedString, Task, canvas, div,
    point, px,
};
use pirap_application::app_usage::{AppUsage, CpuPoint, MEASURE_EVERY, UsageView};
use pirap_application::ports::UsageUnreadable;
use pirap_components::{Named as _, words};
use pirap_text::{Msg, megabytes};
use pirap_themes::tokens;

use super::{DevTools, no_entries};

const NOT_KNOWN_YET: &str = "\u{2013}";
const GRAPH_HOLDS_AT_LEAST: f64 = 40.;
const GRAPH_SECONDS: f32 = 60.;
const CHART_HEIGHT_AT_LEAST: f32 = 48.;

pub(super) type Reading = Result<UsageView, UsageUnreadable>;

#[derive(Default)]
pub(super) struct Performance {
    pub(super) usage: Option<AppUsage>,
    pub(super) reading: Option<Reading>,
    measuring: Option<Task<()>>,
}

impl Performance {
    pub(super) fn follow(&mut self, is_shown: bool, cx: &mut Context<DevTools>) {
        if is_shown == self.measuring.is_some() {
            return;
        }
        if !is_shown {
            self.measuring = None;
            self.reading = None;
            if let Some(usage) = &mut self.usage {
                usage.stop();
            }
            return;
        }
        self.measure();
        self.measuring = Some(cx.spawn(async move |tools, cx| {
            loop {
                cx.background_executor().timer(MEASURE_EVERY).await;
                let measured = tools.update(cx, |tools, cx| {
                    tools.performance.measure();
                    cx.notify();
                });
                if measured.is_err() {
                    return;
                }
            }
        }));
    }

    fn measure(&mut self) {
        if let Some(usage) = &mut self.usage {
            self.reading = Some(usage.measure());
        }
    }

    pub(super) fn view(&self, cx: &App) -> AnyElement {
        match &self.reading {
            Some(Ok(view)) => numbers_and_graph(view, cx),
            Some(Err(UsageUnreadable)) => {
                no_entries(Msg::DevToolsNoUsage, Msg::DevToolsNoUsageAbout, cx)
            }
            None => div().flex_1().into_any_element(),
        }
    }
}

fn percent(of_one_core: f64) -> String {
    format!("{of_one_core:.0}%")
}

fn clock_of(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    format!("{hours}:{minutes:02}:{seconds:02}")
}

fn peak(points: &[CpuPoint]) -> Option<f64> {
    points
        .iter()
        .map(|point| point.percent_of_one_core)
        .reduce(f64::max)
}

struct Metric {
    id: &'static str,
    name: Msg,
    value: String,
    about: Msg,
}

impl Metric {
    fn cell(self, is_last: bool, cx: &App) -> impl IntoElement {
        let tokens = tokens(cx);
        let (name, about) = (self.name.text(cx), self.about.text(cx));
        let spoken = format!("{name}: {}, {about}", self.value);
        div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .named(spoken)
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .px(px(16.))
            .py(px(9.))
            .when(!is_last, |cell| cell.border_r_1().border_color(tokens.line))
            .child(words(name))
            .child(
                words(self.value)
                    .text_size(px(19.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(words(about).text_size(px(12.)).text_color(tokens.muted))
    }
}

fn metrics(view: &UsageView, cx: &App) -> impl IntoElement {
    let tokens = tokens(cx);
    let cpu = view
        .cpu_percent_of_one_core
        .map_or_else(|| NOT_KNOWN_YET.to_owned(), percent);
    div()
        .flex()
        .flex_none()
        .border_b_1()
        .border_color(tokens.line)
        .child(
            Metric {
                id: "dev-cpu",
                name: Msg::DevToolsCpu,
                value: cpu,
                about: Msg::DevToolsOneCore,
            }
            .cell(false, cx),
        )
        .child(
            Metric {
                id: "dev-memory",
                name: Msg::DevToolsMemory,
                value: megabytes(view.memory_bytes),
                about: Msg::DevToolsMemoryPeak {
                    size: megabytes(view.highest_memory_bytes),
                },
            }
            .cell(false, cx),
        )
        .child(
            Metric {
                id: "dev-running",
                name: Msg::DevToolsRunningFor,
                value: clock_of(view.running_for),
                about: Msg::DevToolsSinceOpened,
            }
            .cell(true, cx),
        )
}

fn graph_summary(view: &UsageView) -> Msg {
    match (view.cpu_percent_of_one_core, peak(&view.cpu_last_minute)) {
        (Some(now), Some(peak)) => Msg::DevToolsGraph {
            now: percent(now),
            peak: percent(peak),
        },
        _ => Msg::DevToolsGraphEmpty,
    }
}

fn line_of(points: Vec<CpuPoint>, color: gpui_kit::Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let top =
                peak(&points).map_or(GRAPH_HOLDS_AT_LEAST, |peak| peak.max(GRAPH_HOLDS_AT_LEAST));
            let places = points.iter().map(|at| {
                let from_the_right = at.age.as_secs_f32() / GRAPH_SECONDS;
                let up = (at.percent_of_one_core / top) as f32;
                point(
                    bounds.right() - bounds.size.width * from_the_right,
                    bounds.bottom() - px(1.) - (bounds.size.height - px(2.)) * up,
                )
            });
            let mut path = PathBuilder::stroke(px(2.));
            for (index, place) in places.enumerate() {
                if index == 0 {
                    path.move_to(place);
                } else {
                    path.line_to(place);
                }
            }
            if points.len() > 1
                && let Ok(path) = path.build()
            {
                window.paint_path(path, color);
            }
        },
    )
    .size_full()
}

fn chart(view: &UsageView, cx: &App) -> impl IntoElement {
    let tokens = tokens(cx);
    let about: SharedString = match peak(&view.cpu_last_minute) {
        Some(peak) => Msg::DevToolsLastMinutePeak {
            percent: percent(peak),
        },
        None => Msg::DevToolsLastMinute,
    }
    .text(cx);
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .px(px(16.))
        .py(px(8.))
        .child(
            div()
                .flex()
                .flex_none()
                .gap(px(8.))
                .child(words(Msg::DevToolsCpu.text(cx)).font_weight(FontWeight::BOLD))
                .child(words(about).text_color(tokens.muted)),
        )
        .child(
            div()
                .id("dev-cpu-graph")
                .test_support()
                .role(Role::Image)
                .named(graph_summary(view).text(cx))
                .flex_1()
                .min_h(px(CHART_HEIGHT_AT_LEAST))
                .child(line_of(view.cpu_last_minute.clone(), tokens.accent)),
        )
}

fn numbers_and_graph(view: &UsageView, cx: &App) -> AnyElement {
    let tokens = tokens(cx);
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(
            div()
                .id("dev-usage")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(metrics(view, cx))
                .child(chart(view, cx)),
        )
        .child(
            div()
                .flex_none()
                .px(px(14.))
                .py(px(6.))
                .border_t_1()
                .border_color(tokens.line)
                .text_size(px(12.))
                .text_color(tokens.muted)
                .child(words(Msg::DevToolsUsageOwn.text(cx))),
        )
        .into_any_element()
}
