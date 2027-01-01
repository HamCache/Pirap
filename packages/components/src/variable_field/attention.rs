use gpui_kit::base::input::{InputBaseState, InputModeKind};
use gpui_kit::{Bounds, Pixels, Point};
use pirap_domain::template::Placeholder;

use super::{VariableEvent, VariablePlace};

#[derive(Default)]
pub(crate) struct Attention {
    pub(crate) mouse: Option<Point<Pixels>>,
    pub(crate) reached: Option<VariablePlace>,
    pointed: Option<VariablePlace>,
}

impl Attention {
    pub(crate) fn point(&mut self, place: Option<VariablePlace>) -> Option<VariableEvent> {
        (self.pointed != place).then(|| {
            self.pointed.clone_from(&place);
            VariableEvent::Pointed(place)
        })
    }

    pub(crate) fn reach(&mut self, place: Option<VariablePlace>) -> Option<VariableEvent> {
        (self.reached != place).then(|| {
            self.reached.clone_from(&place);
            VariableEvent::Reached(place)
        })
    }
}

pub(crate) fn place_in<M: InputModeKind>(
    input: &InputBaseState<M>,
    variable: &Placeholder,
) -> Option<VariablePlace> {
    let text = input.input_bounds();
    let start = input.range_to_bounds(&(variable.range.start..variable.range.start))?;
    let end = input.range_to_bounds(&(variable.range.end..variable.range.end))?;
    let whole = if end.top() > start.top() {
        Bounds::from_corners(
            gpui_kit::point(text.left(), start.top()),
            gpui_kit::point(text.right(), end.bottom()),
        )
    } else {
        Bounds::from_corners(start.origin, end.bottom_right())
    };
    let bounds = whole.intersect(&text);
    (!bounds.is_empty()).then(|| VariablePlace {
        name: variable.name.clone(),
        range: variable.range.clone(),
        bounds,
    })
}
