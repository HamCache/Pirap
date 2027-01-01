use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::input::{
    EditorMode, InputBaseState, InputEvent, InputMode, InputModeKind, TextareaMode,
};
use gpui_kit::{App, Subscription};

pub(super) struct Typing {
    changes: Rc<Cell<u64>>,
    _fields: [Subscription; 3],
}

impl Typing {
    pub fn watch(cx: &App) -> Self {
        let changes = Rc::new(Cell::new(0));
        let fields = [
            count_in::<InputMode>(&changes, cx),
            count_in::<TextareaMode>(&changes, cx),
            count_in::<EditorMode>(&changes, cx),
        ];
        Self {
            changes,
            _fields: fields,
        }
    }

    pub fn so_far(&self) -> u64 {
        self.changes.get()
    }
}

fn count_in<M: InputModeKind>(changes: &Rc<Cell<u64>>, cx: &App) -> Subscription {
    let changes = changes.clone();
    cx.observe_new(move |_: &mut InputBaseState<M>, _, cx| {
        let (typed, composed) = (changes.clone(), changes.clone());
        cx.subscribe_self(move |_, event: &InputEvent, _| {
            if matches!(event, InputEvent::Change) {
                typed.set(typed.get() + 1);
            }
        })
        .detach();
        cx.observe_self(move |field, _| {
            if field.is_composing() {
                composed.set(composed.get() + 1);
            }
        })
        .detach();
    })
}
