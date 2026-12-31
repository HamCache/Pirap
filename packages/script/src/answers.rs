use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use pirap_application::ports::{Answer, Sent};
use rquickjs::class::{JsClass, Readable, Trace, Tracer};
use rquickjs::function::Constructor;
use rquickjs::{Class, Ctx, JsLifetime, Result};

use crate::engine::State;

#[derive(Default)]
pub(crate) struct Answers {
    alive: RefCell<HashMap<usize, Arc<Answer>>>,
    last: Cell<usize>,
}

impl Answers {
    fn keep(&self, answer: Arc<Answer>) -> usize {
        let id = self.last.get() + 1;
        self.last.set(id);
        self.alive.borrow_mut().insert(id, answer);
        id
    }

    pub(crate) fn clear(&self) {
        self.alive.take();
    }
}

pub(crate) struct HeldAnswer {
    id: usize,
    bytes: usize,
    state: Weak<State>,
}

impl HeldAnswer {
    pub(crate) fn instance<'js>(
        ctx: &Ctx<'js>,
        state: &Rc<State>,
        answer: Arc<Answer>,
        bytes: usize,
    ) -> Result<Class<'js, Self>> {
        let held = Self {
            id: state.answers().keep(answer),
            bytes,
            state: Rc::downgrade(state),
        };
        Class::instance(ctx.clone(), held)
    }

    pub(crate) fn answer(&self) -> Option<Arc<Answer>> {
        let state = self.state.upgrade()?;
        let alive = state.answers().alive.borrow();
        alive.get(&self.id).cloned()
    }
}

impl Drop for HeldAnswer {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            state.release(self.bytes);
            let answer = state.answers().alive.borrow_mut().remove(&self.id);
            drop(answer);
        }
    }
}

impl<'js> Trace<'js> for HeldAnswer {
    fn trace<'a>(&self, _: Tracer<'a, 'js>) {}
}

// SAFETY: the type has no lifetime of the engine in it.
unsafe impl<'js> JsLifetime<'js> for HeldAnswer {
    type Changed<'to> = Self;
}

impl<'js> JsClass<'js> for HeldAnswer {
    const NAME: &'static str = "Answer";
    type Mutable = Readable;

    fn constructor(_: &Ctx<'js>) -> Result<Option<Constructor<'js>>> {
        Ok(None)
    }
}

pub(crate) fn size_of_answer(answer: &Answer) -> usize {
    let hops: usize = answer.hops.iter().map(|hop| size_of_sent(&hop.sent)).sum();
    size_of::<Answer>()
        + answer.body.len()
        + answer.reason.len()
        + size_of_headers(&answer.headers)
        + size_of_sent(&answer.sent)
        + hops
}

fn size_of_sent(sent: &Sent) -> usize {
    size_of::<Sent>() + sent.method.len() + sent.url.len() + size_of_headers(&sent.headers)
}

fn size_of_headers(headers: &[(String, String)]) -> usize {
    headers
        .iter()
        .map(|header| size_of_val(header) + header.0.len() + header.1.len())
        .sum()
}
