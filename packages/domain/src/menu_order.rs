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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MenuOrder([RailMenu; RailMenu::ALL.len()]);

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "Written", into = "Vec<WrittenMenu>")]
pub struct SavedMenuOrder {
    menus: MenuOrder,
    of_a_newer_app: Vec<MenuOfANewerApp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MenuOfANewerApp {
    place: usize,
    name: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Menus(Vec<WrittenMenu>),
    Unreadable(IgnoredAny),
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum WrittenMenu {
    Known(RailMenu),
    OfANewerApp(String),
    #[serde(skip_serializing)]
    Unreadable(IgnoredAny),
}

impl MenuOrder {
    pub const FIRST: Self = Self(RailMenu::ALL);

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

impl SavedMenuOrder {
    pub fn menus(&self) -> MenuOrder {
        self.menus
    }

    pub fn arrange(&mut self, menus: MenuOrder) {
        self.menus = menus;
    }

    pub fn is_first(&self) -> bool {
        self.menus == MenuOrder::FIRST && self.of_a_newer_app.is_empty()
    }
}

impl From<MenuOrder> for SavedMenuOrder {
    fn from(menus: MenuOrder) -> Self {
        Self {
            menus,
            of_a_newer_app: Vec::new(),
        }
    }
}

impl From<Written> for SavedMenuOrder {
    fn from(written: Written) -> Self {
        let listed = match written {
            Written::Menus(menus) => menus,
            Written::Unreadable(_) => Vec::new(),
        };
        let mut known = Vec::new();
        let mut of_a_newer_app: Vec<MenuOfANewerApp> = Vec::new();
        for menu in listed {
            match menu {
                WrittenMenu::Known(menu) if !known.contains(&menu) => known.push(menu),
                WrittenMenu::OfANewerApp(name)
                    if of_a_newer_app.iter().all(|menu| menu.name != name) =>
                {
                    let place = known.len() + of_a_newer_app.len();
                    of_a_newer_app.push(MenuOfANewerApp { place, name });
                }
                WrittenMenu::Known(_)
                | WrittenMenu::OfANewerApp(_)
                | WrittenMenu::Unreadable(_) => {}
            }
        }
        Self {
            menus: MenuOrder::completed(known),
            of_a_newer_app,
        }
    }
}

impl From<SavedMenuOrder> for Vec<WrittenMenu> {
    fn from(saved: SavedMenuOrder) -> Self {
        let mut written: Self = saved.menus.into_iter().map(WrittenMenu::Known).collect();
        for MenuOfANewerApp { place, name } in saved.of_a_newer_app {
            let place = place.min(written.len());
            written.insert(place, WrittenMenu::OfANewerApp(name));
        }
        written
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

    fn saved(text: &str) -> SavedMenuOrder {
        serde_json::from_str(text).expect("an order is always readable")
    }

    fn read(text: &str) -> [RailMenu; 8] {
        saved(text).menus().into()
    }

    fn written(order: &SavedMenuOrder) -> String {
        serde_json::to_string(order).expect("an order is always writable")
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
        let text = written(&order.into());
        assert!(text.starts_with(r#"["mcp","flows","nfts","load_test""#));
        assert_eq!(read(&text), <[RailMenu; 8]>::from(order));
    }

    #[test]
    fn a_menu_of_a_newer_app_keeps_its_place_whatever_moves() {
        let text = r#"["request","teams","flows","nfts","load_test","history","environment","git","mcp","later"]"#;
        let mut order = saved(text);
        assert!(!order.is_first());
        assert_eq!(written(&order), text);
        order.arrange(order.menus().moved(Mcp, 0));
        assert!(written(&order).starts_with(r#"["mcp","teams","request","flows""#));
        assert!(written(&order).ends_with(r#""git","later"]"#));
        order.arrange(MenuOrder::FIRST);
        assert_eq!(written(&order), text);
        assert_eq!(
            written(&saved(r#"["mcp","teams","mcp",7,"teams"]"#)),
            r#"["request","teams","flows","nfts","load_test","history","environment","git","mcp"]"#
        );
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
