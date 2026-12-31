use gpui_kit::{Bounds, Pixels, Point, Subscription, px};
use pirap_domain::{MenuOrder, RailMenu};

const STILL_A_PRESS: Pixels = px(4.);

pub(super) type Slots = [Bounds<Pixels>; RailMenu::ALL.len()];

pub(super) struct Hold {
    pub menu: RailMenu,
    pub from: Point<Pixels>,
    pub stage: Stage,
}

pub(super) enum Stage {
    Pressed,
    Lifted(Lifted),
    Over,
}

pub(super) struct Lifted {
    pub by: Pixels,
    pub gap: Option<usize>,
    pub _escape: Option<Subscription>,
}

impl Hold {
    pub fn lifted(&self) -> Option<&Lifted> {
        match &self.stage {
            Stage::Lifted(lifted) => Some(lifted),
            Stage::Pressed | Stage::Over => None,
        }
    }

    pub fn has_left_its_place(&self, at: Point<Pixels>) -> bool {
        (at.y - self.from.y).abs() > STILL_A_PRESS
    }
}

pub(super) fn gap_at(y: Pixels, held: RailMenu, order: &MenuOrder, slots: &Slots) -> Option<usize> {
    let from = order.place_of(held);
    let mut others = slots.iter().enumerate().filter(|(place, _)| *place != from);
    let below = others.find(|(_, slot)| y < slot.center().y);
    let gap = below.map_or(slots.len(), |(place, _)| place);
    (gap != from + 1).then_some(gap)
}

pub(super) fn place_in(gap: usize, from: usize) -> usize {
    if gap > from { gap - 1 } else { gap }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, size};

    #[test]
    fn the_line_shows_only_where_the_menu_would_change_its_place() {
        let slot = |place| {
            let top = px(place as f32 * 10.);
            Bounds::new(point(px(0.), top), size(px(70.), px(10.)))
        };
        let slots: Slots = std::array::from_fn(slot);
        let order = MenuOrder::FIRST;
        for (y, gap, place) in [
            (-50., Some(0), 0),
            (4., Some(0), 0),
            (6., Some(1), 1),
            (16., None, 2),
            (25., None, 2),
            (34., None, 2),
            (36., Some(4), 3),
            (74., Some(7), 6),
            (76., Some(8), 7),
            (900., Some(8), 7),
        ] {
            let found = gap_at(px(y), RailMenu::Nfts, &order, &slots);
            assert_eq!(found, gap, "{y}");
            assert_eq!(found.map_or(2, |gap| place_in(gap, 2)), place, "{y}");
        }
    }
}
