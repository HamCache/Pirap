mod frames;
mod requests;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use gpui_kit::profiler::{FrameTimingCollector, set_trace_enabled};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, ScrollStrategy,
    UniformListScrollHandle, Window, WindowingRequest,
};
use pirap_domain::{HistoryMenu, VarName};

use crate::desk::{Backend, Desk};
use crate::screens::branches::model::GitView;
use crate::screens::environment::model::{Shown, Source, VariableKind, VariableRow};
use crate::screens::history::model::Period;
use crate::shared::{Command, Menu};
use crate::shell::Shell;
use crate::window::{Launch, open, prepare};

pub use frames::{Frames, percentile};

const TICK: Duration = Duration::from_nanos(16_666_667);
const SCENE: Duration = Duration::from_secs(4);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const SETTLE: Duration = Duration::from_secs(2);
const IDLE: Duration = Duration::from_secs(2);
const IDLE_SAMPLES: usize = 5;
const VARIABLES: usize = 2000;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum NotMeasured {
    #[error(
        "{scene}: {drawn} of about {wanted} frames were drawn, the longest gap was {longest:?}"
    )]
    TooFewFrames {
        scene: &'static str,
        drawn: usize,
        wanted: usize,
        longest: Duration,
    },
    #[error("{scene}: the list moved {travelled} of {rows} rows")]
    HardlyScrolled {
        scene: &'static str,
        travelled: usize,
        rows: usize,
    },
    #[error("{scene}: {typed} of {keys} keys were typed")]
    HardlyTyped {
        scene: &'static str,
        typed: usize,
        keys: usize,
    },
    #[error("{0} did not come in time")]
    NeverCame(&'static str),
    #[error("this is not a release build")]
    DebugBuild,
    #[error("the window did not open: {0}")]
    NoWindow(String),
    #[error("this system did not give {0}")]
    NoReading(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Start,
    Lists,
    Requests,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub workspace: PathBuf,
    pub is_on_screen: bool,
    pub part: Part,
}

pub struct Served {
    pub url: String,
    pub arrived: Receiver<Instant>,
}

#[derive(Clone, Copy)]
pub struct Probe {
    pub memory_in_megabytes: fn() -> Option<f64>,
    pub cpu_time: fn() -> Duration,
    pub serve_a_big_answer: fn() -> Option<Served>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Measured {
    Start,
    Lists {
        frame_in_ms: Vec<f64>,
        memory_in_megabytes: f64,
        idle_cpu_in_percent: Vec<f64>,
    },
    Requests {
        tabs_frame_in_ms: Vec<f64>,
        typing_frame_in_ms: Vec<f64>,
        answer_in_ms: Vec<f64>,
        answer_stall_in_ms: Vec<f64>,
    },
}

#[derive(Clone, Copy)]
enum Scene {
    History,
    Variables,
    GitGraph,
    Requests,
}

impl Scene {
    const LISTS: [Self; 3] = [Self::History, Self::Variables, Self::GitGraph];

    fn name(self) -> &'static str {
        match self {
            Self::History => "history",
            Self::Variables => "variables",
            Self::GitGraph => "git graph",
            Self::Requests => "requests with 50 tabs",
        }
    }
}

struct Stage {
    window: AnyWindowHandle,
    desk: Entity<Desk>,
    is_on_screen: bool,
}

pub fn run(
    backend: Backend,
    plan: Plan,
    probe: Probe,
    on_content: impl FnOnce() + 'static,
    finish: impl FnOnce(Result<Measured, NotMeasured>) -> i32 + 'static,
) {
    let launch = Launch {
        workspace: Some(plan.workspace.clone()),
        is_background: true,
        is_hidden: !plan.is_on_screen,
        ..Launch::default()
    };
    gpui_kit::application()
        .with_assets(pirap_icons::Assets)
        .with_windowing(WindowingRequest::Headless)
        .run(move |cx: &mut App| {
            prepare(cx);
            let opening = open(backend, &launch, cx);
            cx.spawn(async move |cx| {
                let result = match opening.await {
                    Ok((window, desk)) => {
                        let stage = Stage {
                            window,
                            desk,
                            is_on_screen: plan.is_on_screen,
                        };
                        let result = stage.play(&plan, probe, on_content, cx).await;
                        stage.desk.update(cx, |desk, cx| desk.finish(cx));
                        result
                    }
                    Err(error) => Err(NotMeasured::NoWindow(error.to_string())),
                };
                std::process::exit(finish(result));
            })
            .detach();
        });
}

impl Stage {
    async fn play(
        &self,
        plan: &Plan,
        probe: Probe,
        on_content: impl FnOnce(),
        cx: &mut AsyncApp,
    ) -> Result<Measured, NotMeasured> {
        match plan.part {
            Part::Start | Part::Lists => self.open_the_variables(cx).await?,
            Part::Requests => self.open_the_requests(cx).await?,
        }
        self.draw(cx)?;
        on_content();
        match plan.part {
            Part::Start => Ok(Measured::Start),
            _ if cfg!(debug_assertions) => Err(NotMeasured::DebugBuild),
            Part::Lists => self.play_lists(probe, cx).await,
            Part::Requests => self.play_requests(probe, cx).await,
        }
    }

    async fn open_the_variables(&self, cx: &mut AsyncApp) -> Result<(), NotMeasured> {
        self.wait_for(
            "the first content",
            cx,
            |desk, cx| {
                let shell = desk.shell.read(cx);
                !shell.is_choosing() && !shell.environment.read(cx).model.rows.is_empty()
            },
            None,
        )
        .await
    }

    async fn play_lists(&self, probe: Probe, cx: &mut AsyncApp) -> Result<Measured, NotMeasured> {
        let mut frame_in_ms = Vec::new();
        for scene in Scene::LISTS {
            let rows = self.prepare(scene, cx).await?;
            let frames = self.scroll(scene, rows, cx).await?;
            frame_in_ms.extend(in_milliseconds(&frames.work));
        }
        self.leave(cx)?;
        cx.background_executor().timer(SETTLE).await;
        let memory = (probe.memory_in_megabytes)().ok_or(NotMeasured::NoReading("the memory"))?;
        let mut idle_cpu_in_percent = Vec::new();
        for _ in 0..IDLE_SAMPLES {
            let (started, before) = (Instant::now(), (probe.cpu_time)());
            cx.background_executor().timer(IDLE).await;
            let used = (probe.cpu_time)().saturating_sub(before);
            let share = used.as_secs_f64() / started.elapsed().as_secs_f64();
            idle_cpu_in_percent.push(share * 100.);
        }
        Ok(Measured::Lists {
            frame_in_ms,
            memory_in_megabytes: memory,
            idle_cpu_in_percent,
        })
    }

    fn update<T>(
        &self,
        cx: &mut AsyncApp,
        change: impl FnOnce(&Desk, &mut Window, &mut App) -> T,
    ) -> Result<T, NotMeasured> {
        let desk = self.desk.clone();
        cx.update_window(self.window, |_, window, cx| {
            desk.update(cx, |desk, cx| change(desk, window, cx))
        })
        .map_err(|error| NotMeasured::NoWindow(error.to_string()))
    }

    fn draw(&self, cx: &mut AsyncApp) -> Result<(), NotMeasured> {
        cx.update_window(self.window, |_, window, cx| window.draw(cx).clear(cx))
            .map_err(|error| NotMeasured::NoWindow(error.to_string()))
    }

    fn ask(&self, command: Command, cx: &mut AsyncApp) -> Result<(), NotMeasured> {
        self.update(cx, |desk, _, cx| {
            let outbox = desk.shell.read(cx).outbox.clone();
            outbox.send(command, cx);
        })
    }

    async fn wait_for(
        &self,
        what: &'static str,
        cx: &mut AsyncApp,
        is_there: impl Fn(&Desk, &App) -> bool,
        ask: Option<Command>,
    ) -> Result<(), NotMeasured> {
        let started = Instant::now();
        while !self.update(cx, |desk, _, cx| is_there(desk, cx))? {
            if let Some(ask) = ask.clone() {
                self.ask(ask, cx)?;
            }
            if started.elapsed() > LONGEST_WAIT {
                return Err(NotMeasured::NeverCame(what));
            }
            let step = Duration::from_millis(2);
            cx.background_executor().timer(step).await;
        }
        Ok(())
    }

    async fn load_all(
        &self,
        what: &'static str,
        more: Command,
        cx: &mut AsyncApp,
        loaded: impl Fn(&Shell, &App) -> Option<(usize, bool)>,
    ) -> Result<usize, NotMeasured> {
        let rows = std::cell::Cell::new(0);
        self.wait_for(
            what,
            cx,
            |desk, cx| {
                let shell = desk.shell.read(cx);
                loaded(shell, cx).is_some_and(|(count, has_more)| {
                    rows.set(count);
                    !has_more
                })
            },
            Some(more),
        )
        .await?;
        Ok(rows.get())
    }

    async fn prepare(&self, scene: Scene, cx: &mut AsyncApp) -> Result<usize, NotMeasured> {
        match scene {
            Scene::History => {
                self.update(cx, |desk, _, cx| {
                    desk.shell.update(cx, |shell, cx| {
                        shell.show(Menu::History, cx);
                        let everything = Command::ShowHistory {
                            menu: HistoryMenu::Workspace,
                            period: Period::Everything,
                            who: None,
                            branch: None,
                        };
                        shell.outbox.send(everything, cx);
                    });
                })?;
                let more = Command::LoadMoreHistory;
                self.load_all("the history", more, cx, |shell, cx| {
                    let model = &shell.history.read(cx).model;
                    let is_there = !model.is_loading && model.period == Period::Everything;
                    is_there.then_some((model.entries.len(), model.has_more))
                })
                .await
            }
            Scene::Variables => {
                self.update(cx, |desk, _, cx| {
                    desk.shell
                        .update(cx, |shell, cx| shell.show(Menu::Environment, cx));
                })?;
                cx.background_executor().timer(SETTLE).await;
                self.update(cx, |desk, window, cx| {
                    let screen = desk.shell.read(cx).environment.clone();
                    screen.update(cx, |screen, cx| {
                        let mut model = screen.model.clone();
                        model.rows = many_variables();
                        screen.set(model, window, cx);
                    });
                })?;
                Ok(VARIABLES)
            }
            Scene::GitGraph => {
                self.update(cx, |desk, window, cx| {
                    let panel = desk.shell.read(cx).branches.clone();
                    panel.update(cx, |panel, cx| panel.open(window, cx));
                })?;
                let more = Command::LoadMoreCommits;
                self.load_all("the git graph", more, cx, |shell, cx| {
                    match &shell.branches.read(cx).model.view {
                        GitView::Ready {
                            commits, has_more, ..
                        } => Some((commits.len(), *has_more)),
                        GitView::Loading | GitView::NoRepository | GitView::Unreadable(_) => None,
                    }
                })
                .await
            }
            Scene::Requests => self.open_the_tabs(cx).await,
        }
    }

    fn leave(&self, cx: &mut AsyncApp) -> Result<(), NotMeasured> {
        self.update(cx, |desk, window, cx| {
            let panel = desk.shell.read(cx).branches.clone();
            panel.update(cx, |panel, cx| panel.close(window, cx));
        })?;
        self.draw(cx)
    }

    fn scroll_to(
        &self,
        scene: Scene,
        row: usize,
        rows: usize,
        cx: &mut AsyncApp,
    ) -> Result<usize, NotMeasured> {
        self.update(cx, |desk, _, cx| {
            let shell = desk.shell.read(cx);
            let (list, view) = match scene {
                Scene::History => (shell.history.read(cx).list(), shell.history.entity_id()),
                Scene::Variables => (
                    shell.environment.read(cx).list(),
                    shell.environment.entity_id(),
                ),
                Scene::GitGraph => (shell.branches.read(cx).list(), shell.branches.entity_id()),
                Scene::Requests => (shell.request.read(cx).list(), shell.request.entity_id()),
            };
            let top = top_row(&list, rows);
            list.scroll_to_item_strict(row, ScrollStrategy::Top);
            cx.notify(view);
            top
        })
    }

    async fn scroll(
        &self,
        scene: Scene,
        rows: usize,
        cx: &mut AsyncApp,
    ) -> Result<Frames, NotMeasured> {
        self.scroll_to(scene, 0, rows, cx)?;
        self.draw(cx)?;
        let (mut first, mut last) = (usize::MAX, 0);
        let frames = self
            .pace(cx, |share, cx| {
                let row = (share * rows as f64) as usize;
                let top = self.scroll_to(scene, row.min(rows.saturating_sub(1)), rows, cx)?;
                (first, last) = (first.min(top), last.max(top));
                Ok(())
            })
            .await?;
        self.tell(scene.name(), &format!("{rows} rows"), &frames);
        let travelled = last.saturating_sub(first);
        frames.check(scene.name(), SCENE, travelled, rows)?;
        Ok(frames)
    }

    async fn pace(
        &self,
        cx: &mut AsyncApp,
        mut step: impl FnMut(f64, &mut AsyncApp) -> Result<(), NotMeasured>,
    ) -> Result<Frames, NotMeasured> {
        set_trace_enabled(self.is_on_screen);
        let mut collector = FrameTimingCollector::new();
        let mut frames = Frames::default();
        let started = Instant::now();
        let mut drawn_at = None::<Instant>;
        while started.elapsed() < SCENE {
            let tick = Instant::now();
            step(started.elapsed().as_secs_f64() / SCENE.as_secs_f64(), cx)?;
            if !self.is_on_screen {
                self.draw(cx)?;
                frames.work.push(tick.elapsed());
                if let Some(before) = drawn_at.replace(tick) {
                    frames.intervals.push(tick.duration_since(before));
                }
            }
            let rest = TICK.saturating_sub(tick.elapsed());
            cx.background_executor().timer(rest).await;
        }
        if self.is_on_screen {
            let events = collector.collect_unseen();
            frames = Frames::of_the_display(&events, self.window.window_id());
            set_trace_enabled(false);
        }
        Ok(frames)
    }

    fn tell(&self, scene: &str, amount: &str, frames: &Frames) {
        let ms = |share| percentile(&frames.work, share).as_secs_f64() * 1000.;
        let late = if self.is_on_screen {
            format!("{:.1}% late", frames.late_share() * 100.)
        } else {
            "late frames not measured in a hidden window".to_owned()
        };
        eprintln!(
            "perf: {scene}, {amount}, {} frames, work p50 {:.2} ms, p95 {:.2} ms, longest {:.2} ms, {late}",
            frames.work.len(),
            ms(0.5),
            ms(0.95),
            ms(1.),
        );
    }
}

fn in_milliseconds(times: &[Duration]) -> Vec<f64> {
    times
        .iter()
        .map(|time| time.as_secs_f64() * 1000.)
        .collect()
}

fn top_row(list: &UniformListScrollHandle, rows: usize) -> usize {
    let list = list.0.borrow();
    let size = list.last_item_size.unwrap_or_default();
    let height = f32::from(size.contents.height);
    let above = -f32::from(list.base_handle.offset().y);
    if height > 0. {
        (above / height * rows as f32) as usize
    } else {
        0
    }
}

fn many_variables() -> Vec<VariableRow> {
    (0..VARIABLES)
        .filter_map(|number| {
            let is_secret = number % 5 == 0;
            Some(VariableRow {
                name: VarName::parse(&format!("variable_{number}")).ok()?,
                value: if is_secret {
                    Shown::Hidden
                } else {
                    Shown::Plain(format!("https://service-{number}.example.test").into())
                },
                kind: if is_secret {
                    VariableKind::Secret
                } else {
                    VariableKind::Normal
                },
                source: Source::Typed,
                is_from_script: false,
                is_in_the_file: true,
                is_edited: number % 7 == 0,
                is_off: false,
            })
        })
        .collect()
}
