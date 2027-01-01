use std::time::{Duration, Instant};

use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, Keystroke, Window};
use pirap_application::session::TreeKind;
use pirap_domain::request::{Body, RawLanguage};
use pirap_domain::{DocPath, Extra};

use crate::desk::Desk;
use crate::screens::RequestScreen;
use crate::screens::request::model::{RequestChange, RequestCommand};
use crate::shared::{Command, Menu};

use super::frames::{AnswerOnScreen, Frames, longest_gap};
use super::{
    LONGEST_WAIT, Measured, NotMeasured, Probe, SCENE, Scene, Served, Stage, TICK, in_milliseconds,
};

const TABS: usize = 50;
const SENDS: usize = 5;
const BETWEEN_SENDS: Duration = Duration::from_secs(1);
const LINES_OF_THE_BODY: usize = 400;

#[derive(Clone, Copy)]
enum Field {
    Address,
    Body,
}

impl Field {
    fn name(self) -> &'static str {
        match self {
            Self::Address => "typing in the URL box",
            Self::Body => "typing in the JSON body",
        }
    }

    fn typed(self, screen: &RequestScreen, cx: &App) -> usize {
        match self {
            Self::Address => screen.typed_address(cx).len(),
            Self::Body => screen.typed_body(cx).len(),
        }
    }
}

impl Stage {
    pub(super) async fn play_requests(
        &self,
        probe: Probe,
        cx: &mut AsyncApp,
    ) -> Result<Measured, NotMeasured> {
        let rows = self.prepare(Scene::Requests, cx).await?;
        let scrolled = self.scroll(Scene::Requests, rows, cx).await?;
        let mut typed = self.type_into(Field::Address, cx).await?.work;
        self.write_a_json_body(cx).await?;
        typed.extend(self.type_into(Field::Body, cx).await?.work);
        let served = (probe.serve_a_big_answer)().ok_or(NotMeasured::NoReading("a server"))?;
        self.edit(RequestChange::Address(served.url.clone()), cx)?;
        let mut answers = Vec::new();
        for _ in 0..SENDS {
            answers.push(self.send(&served, cx).await?);
        }
        let took: Vec<_> = answers.iter().map(|answer| answer.took).collect();
        let stalls: Vec<_> = answers.iter().map(|answer| answer.stall).collect();
        Ok(Measured::Requests {
            tabs_frame_in_ms: in_milliseconds(&scrolled.work),
            typing_frame_in_ms: in_milliseconds(&typed),
            answer_in_ms: in_milliseconds(&took),
            answer_stall_in_ms: in_milliseconds(&stalls),
        })
    }

    pub(super) async fn open_the_requests(&self, cx: &mut AsyncApp) -> Result<(), NotMeasured> {
        let is_there = |desk: &Desk, cx: &App| !desk.shell.read(cx).is_choosing();
        self.wait_for("the workspace", cx, is_there, None).await?;
        self.update(cx, |desk, _, cx| {
            desk.shell
                .update(cx, |shell, cx| shell.show(Menu::Request, cx));
        })?;
        let is_there = |desk: &Desk, cx: &App| !screen(desk, cx).model.menu.tree.is_empty();
        self.wait_for("the tree of requests", cx, is_there, None)
            .await
    }

    pub(super) async fn open_the_tabs(&self, cx: &mut AsyncApp) -> Result<usize, NotMeasured> {
        self.open_every_group(cx).await?;
        let (rows, requests) = self.update(cx, |desk, _, cx| {
            let tree = &screen(desk, cx).model.menu.tree;
            let requests = tree
                .iter()
                .filter(|item| matches!(item.kind, TreeKind::Request { .. }));
            let paths: Vec<DocPath> = requests.map(|item| item.path.clone()).collect();
            (tree.len(), paths)
        })?;
        let apart = (requests.len() / TABS).max(1);
        for path in requests.into_iter().step_by(apart).take(TABS) {
            self.ask(Command::Request(RequestCommand::Keep(path)), cx)?;
        }
        let are_open = |desk: &Desk, cx: &App| {
            let model = &screen(desk, cx).model;
            let has_a_place = model.page.as_ref().is_some_and(|page| page.place.is_some());
            model.menu.tabs.len() == TABS && has_a_place
        };
        self.wait_for("50 open requests", cx, are_open, None)
            .await?;
        Ok(rows)
    }

    async fn open_every_group(&self, cx: &mut AsyncApp) -> Result<(), NotMeasured> {
        let started = Instant::now();
        while started.elapsed() < LONGEST_WAIT {
            let closed: Vec<DocPath> = self.update(cx, |desk, _, cx| {
                let tree = screen(desk, cx).model.menu.tree.iter();
                let closed = tree
                    .filter(|item| !item.is_open && !matches!(item.kind, TreeKind::Request { .. }));
                closed.map(|item| item.path.clone()).collect()
            })?;
            if closed.is_empty() {
                return Ok(());
            }
            for path in closed {
                let open = RequestCommand::OpenGroup {
                    path,
                    is_open: true,
                };
                self.ask(Command::Request(open), cx)?;
            }
        }
        Err(NotMeasured::NeverCame("the open tree of requests"))
    }

    fn edit(&self, change: RequestChange, cx: &mut AsyncApp) -> Result<(), NotMeasured> {
        let place = self.update(cx, |desk, _, cx| {
            let page = screen(desk, cx).model.page.as_ref();
            page.and_then(|page| page.place.clone())
        })?;
        let place = place.ok_or(NotMeasured::NeverCame("a request to edit"))?;
        self.ask(Command::Request(RequestCommand::Edit { place, change }), cx)
    }

    fn on_the_screen(
        &self,
        cx: &mut AsyncApp,
        change: impl FnOnce(&mut RequestScreen, &mut Window, &mut Context<RequestScreen>),
    ) -> Result<(), NotMeasured> {
        self.update(cx, |desk, window, cx| {
            let screen: Entity<RequestScreen> = desk.shell.read(cx).request.clone();
            screen.update(cx, |screen, cx| change(screen, window, cx));
        })?;
        self.draw(cx)
    }

    async fn write_a_json_body(&self, cx: &mut AsyncApp) -> Result<(), NotMeasured> {
        let text = a_json_body();
        let length = text.len();
        let body = Body::Raw {
            language: RawLanguage::Json,
            text,
            extra: Extra::default(),
        };
        self.edit(RequestChange::Body(body), cx)?;
        self.on_the_screen(cx, RequestScreen::show_the_body)?;
        let is_there = |desk: &Desk, cx: &App| Field::Body.typed(screen(desk, cx), cx) == length;
        self.wait_for("the JSON body", cx, is_there, None).await
    }

    async fn type_into(&self, field: Field, cx: &mut AsyncApp) -> Result<Frames, NotMeasured> {
        self.on_the_screen(cx, |screen, window, cx| match field {
            Field::Address => screen.focus_the_address(window, cx),
            Field::Body => screen.focus_the_body(LINES_OF_THE_BODY / 2, window, cx),
        })?;
        let length = |desk: &Desk, _: &mut Window, cx: &mut App| field.typed(screen(desk, cx), cx);
        let before = self.update(cx, length)?;
        let mut keys = 0;
        let frames = self
            .pace(cx, |_, cx| {
                keys += 1;
                self.press(letter(keys), cx)
            })
            .await?;
        let typed = self.update(cx, length)?.saturating_sub(before);
        self.tell(field.name(), &format!("{typed} of {keys} keys"), &frames);
        frames.check_typing(field.name(), SCENE, typed, keys)?;
        Ok(frames)
    }

    fn press(&self, key: char, cx: &mut AsyncApp) -> Result<(), NotMeasured> {
        let keystroke = Keystroke {
            key: key.to_string(),
            ..Keystroke::default()
        };
        cx.update_window(self.window, |_, window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })
        .map_err(|error| NotMeasured::NoWindow(error.to_string()))
    }

    async fn send(
        &self,
        served: &Served,
        cx: &mut AsyncApp,
    ) -> Result<AnswerOnScreen, NotMeasured> {
        let path = self.update(cx, |desk, _, cx| {
            let page = screen(desk, cx).model.page.as_ref();
            page.map(|page| page.item.path.clone())
        })?;
        let path = path.ok_or(NotMeasured::NeverCame("a request to send"))?;
        self.ask(Command::Request(RequestCommand::Send(path)), cx)?;
        let started = Instant::now();
        let mut arrived = None;
        let mut drawn = Vec::new();
        let shown = loop {
            if started.elapsed() > LONGEST_WAIT {
                return Err(NotMeasured::NeverCame("the answer of 10 MB"));
            }
            drawn.push(self.draw_one_frame(cx).await?);
            arrived = arrived.or_else(|| served.arrived.try_recv().ok());
            if let Some(arrived) = arrived
                && let Some(shown) = drawn.last().copied()
                && self.update(cx, |desk, _, cx| screen(desk, cx).has_drawn_the_answer(cx))?
            {
                break (arrived, shown);
            }
        };
        let answer = AnswerOnScreen::new(shown.0, shown.1, &drawn);
        let mut after = vec![shown.1];
        while shown.1.elapsed() < BETWEEN_SENDS {
            after.push(self.draw_one_frame(cx).await?);
        }
        eprintln!(
            "perf: answer of 10 MB, first lines after {:.0} ms, longest stall {:.0} ms, {:.0} ms in the second after",
            answer.took.as_secs_f64() * 1000.,
            answer.stall.as_secs_f64() * 1000.,
            longest_gap(shown.1, &after).as_secs_f64() * 1000.,
        );
        Ok(answer)
    }

    async fn draw_one_frame(&self, cx: &mut AsyncApp) -> Result<Instant, NotMeasured> {
        let tick = Instant::now();
        self.draw(cx)?;
        let drawn = Instant::now();
        cx.background_executor()
            .timer(TICK.saturating_sub(tick.elapsed()))
            .await;
        Ok(drawn)
    }
}

fn screen<'a>(desk: &Desk, cx: &'a App) -> &'a RequestScreen {
    desk.shell.read(cx).request.read(cx)
}

fn letter(number: usize) -> char {
    char::from(b'a' + (number % 26) as u8)
}

fn a_json_body() -> String {
    let lines: Vec<_> = (2..LINES_OF_THE_BODY)
        .map(|number| format!("  \"field_{number}\": \"value {number}\""))
        .collect();
    format!("{{\n{}\n}}", lines.join(",\n"))
}
