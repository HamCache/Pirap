use gpui_kit::{Bounds, Pixels, Point, Size, point, px};

const WIDTH: f32 = 420.;
const MARGIN: f32 = 8.;
const ROOMY: f32 = 340.;
pub(super) const GAP: f32 = 10.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Over {
    Below,
    Above,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Place {
    pub(super) over: Over,
    pub(super) width: Pixels,
    pub(super) tallest: Pixels,
    left: Pixels,
    edge: Pixels,
}

impl Place {
    pub(super) fn beside(variable: Bounds<Pixels>, window: Size<Pixels>) -> Self {
        let margin = px(MARGIN);
        let width = px(WIDTH).min(window.width - margin * 2.);
        let top = variable.top().clamp(px(0.), window.height);
        let bottom = variable.bottom().clamp(px(0.), window.height);
        let around = px(GAP) + margin;
        let (below, above) = (window.height - bottom - around, top - around);
        let (over, tallest) = if below >= px(ROOMY) || below >= above {
            (Over::Below, below)
        } else {
            (Over::Above, above)
        };
        let last = (window.width - width - margin).max(margin);
        Self {
            over,
            width,
            tallest: tallest.max(px(0.)),
            left: variable.left().clamp(margin, last),
            edge: match over {
                Over::Below => bottom,
                Over::Above => top,
            },
        }
    }

    pub(super) fn origin(&self, height: Pixels) -> Point<Pixels> {
        match self.over {
            Over::Below => point(self.left, self.edge),
            Over::Above => point(self.left, self.edge - height),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    fn card(x: f32, y: f32, height: f32) -> (Place, Bounds<Pixels>, Bounds<Pixels>) {
        let window = size(px(900.), px(624.));
        let variable = Bounds::new(point(px(x), px(y)), size(px(80.), px(20.)));
        let place = Place::beside(variable, window);
        let height = px(height).min(place.tallest) + px(GAP);
        let card = Bounds::new(place.origin(height), size(place.width, height));
        (place, variable, card)
    }

    #[test]
    fn the_card_stays_in_the_window_and_off_its_variable() {
        for y in (0..=600).step_by(20) {
            for x in [0., 300., 700., 890.] {
                for height in [150., 320., 900.] {
                    let (place, variable, card) = card(x, y as f32, height);
                    assert!(card.left() >= px(8.) && card.right() <= px(892.), "{x} {y}");
                    assert!(card.top() >= px(8.) || place.over == Over::Below);
                    assert!(card.bottom() <= px(616.) || place.over == Over::Above);
                    assert!(!card.intersects(&variable), "{x} {y} {height}");
                    assert!(place.tallest >= px(280.), "{y}: {place:?}");
                }
            }
        }
    }

    #[test]
    fn a_taller_card_stays_on_its_side() {
        for y in [100., 300., 500.] {
            let sides = [120., 260., 330.].map(|height| card(200., y, height).0.over);
            assert!(sides.iter().all(|side| *side == sides[0]));
        }
    }
}
