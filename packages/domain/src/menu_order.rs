use std::array;

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RailMenu {
    Request,
    Flows,
    Nfts,
    LoadTest,
    History,
    Environment,
    Git,
    Mcp,
}

impl RailMenu {
    pub const ALL: [Self; 8] = [
        Self::Request,
        Self::Flows,
        Self::Nfts,
        Self::LoadTest,
        Self::History,
        Self::Environment,
        Self::Git,
        Self::Mcp,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "Written", into = "[RailMenu; RailMenu::ALL.len()]")]
pub struct MenuOrder([RailMenu; RailMenu::ALL.len()]);

#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Menus(Vec<WrittenMenu>),
    Unreadable(IgnoredAny),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WrittenMenu {
    Known(RailMenu),
    Unknown(IgnoredAny),
}

impl MenuOrder {
    pub const FIRST: Self = Self(RailMenu::ALL);

    pub fn is_first(&self) -> bool {
        *self == Self::FIRST
    }

    pub fn at(&self, place: usize) -> Option<RailMenu> {
        self.0.get(place).copied()
    }

    pub fn place_of(&self, menu: RailMenu) -> usize {
        self.0.iter().take_while(|other| **other != menu).count()
    }

    #[must_use]
    pub fn moved(mut self, menu: RailMenu, to: usize) -> Self {
        let from = self.place_of(menu);
        let to = to.min(self.0.len() - 1);
        if from < to {
            self.0[from..=to].rotate_left(1);
        } else {
            self.0[to..=from].rotate_right(1);
        }
        self
    }

    fn completed(listed: impl IntoIterator<Item = RailMenu>) -> Self {
        let mut menus = Vec::with_capacity(RailMenu::ALL.len());
        for menu in listed {
            if !menus.contains(&menu) {
                menus.push(menu);
            }
        }
        for (place, menu) in RailMenu::ALL.into_iter().enumerate() {
            if !menus.contains(&menu) {
                menus.insert(place.min(menus.len()), menu);
            }
        }
        menus.try_into().map_or(Self::FIRST, Self)
    }
}

impl Default for MenuOrder {
    fn default() -> Self {
        Self::FIRST
    }
}

impl IntoIterator for MenuOrder {
    type Item = RailMenu;
    type IntoIter = array::IntoIter<RailMenu, { RailMenu::ALL.len() }>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl From<Written> for MenuOrder {
    fn from(written: Written) -> Self {
        let listed = match written {
            Written::Menus(menus) => menus,
            Written::Unreadable(_) => Vec::new(),
        };
        Self::completed(listed.into_iter().filter_map(|menu| match menu {
            WrittenMenu::Known(menu) => Some(menu),
            WrittenMenu::Unknown(_) => None,
        }))
    }
}

impl From<MenuOrder> for [RailMenu; RailMenu::ALL.len()] {
    fn from(order: MenuOrder) -> Self {
        order.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RailMenu::{Environment, Flows, Git, History, LoadTest, Mcp, Nfts, Request};

    fn read(text: &str) -> [RailMenu; 8] {
        serde_json::from_str::<MenuOrder>(text)
            .expect("an order is always readable")
            .into()
    }

    #[test]
    fn a_menu_moves_up_and_down_and_the_others_close_the_gap() {
        let order = MenuOrder::FIRST;
        for (menu, to, wanted) in [
            (
                Git,
                0,
                [
                    Git,
                    Request,
                    Flows,
                    Nfts,
                    LoadTest,
                    History,
                    Environment,
                    Mcp,
                ],
            ),
            (
                Request,
                2,
                [
                    Flows,
                    Nfts,
                    Request,
                    LoadTest,
                    History,
                    Environment,
                    Git,
                    Mcp,
                ],
            ),
            (
                Flows,
                99,
                [
                    Request,
                    Nfts,
                    LoadTest,
                    History,
                    Environment,
                    Git,
                    Mcp,
                    Flows,
                ],
            ),
            (History, 4, RailMenu::ALL),
        ] {
            let moved = order.moved(menu, to);
            assert_eq!(<[RailMenu; 8]>::from(moved), wanted);
            assert_eq!(moved.at(to.min(7)), Some(menu));
            assert_eq!(moved.place_of(menu), to.min(7));
        }
        assert_eq!(order.at(8), None);
    }

    #[test]
    fn an_order_comes_back_as_it_was_written() {
        let order = MenuOrder::FIRST.moved(Mcp, 1).moved(Request, 7);
        let text = serde_json::to_string(&order).expect("an order is always writable");
        assert!(text.starts_with(r#"["mcp","flows","nfts","load_test""#));
        assert_eq!(read(&text), <[RailMenu; 8]>::from(order));
    }

    #[test]
    fn a_name_that_is_repeated_or_unknown_is_skipped() {
        let wanted = [
            Git,
            Mcp,
            Request,
            Flows,
            Nfts,
            LoadTest,
            History,
            Environment,
        ];
        let text = r#"["git","mcp","git","settings",7,null,{"a":1},"request","flows","nfts",
            "load_test","mcp","history","environment"]"#;
        assert_eq!(read(text), wanted);
    }

    #[test]
    fn a_missing_menu_takes_its_first_place() {
        let text = r#"["mcp","git","environment","history","load_test","request"]"#;
        assert_eq!(
            read(text),
            [
                Mcp,
                Flows,
                Nfts,
                Git,
                Environment,
                History,
                LoadTest,
                Request
            ]
        );
        assert_eq!(read(r#"["git"]"#), RailMenu::ALL);
    }

    #[test]
    fn an_order_that_is_not_a_list_is_the_first_order() {
        for text in ["[]", "null", "5", r#""git""#, r#"{"git":1}"#] {
            assert_eq!(read(text), RailMenu::ALL, "{text}");
        }
    }
}
