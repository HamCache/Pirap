use std::collections::{BTreeSet, HashMap};

use crate::doc_path::{DocKind, DocPath};
use crate::name::clash_key;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedPath {
    pub path: DocPath,
    pub name: String,
}

pub fn order_entry(path: &DocPath) -> String {
    match path.kind() {
        DocKind::Request => format!("{}.yaml", path.file_stem()),
        _ => path.file_stem().to_owned(),
    }
}

pub fn is_listed(order: &[String], path: &DocPath) -> bool {
    let wanted = clash_key(&order_entry(path));
    order.iter().any(|entry| clash_key(entry) == wanted)
}

pub fn in_order(items: Vec<NamedPath>, order: &[String]) -> Vec<DocPath> {
    let mut places = HashMap::new();
    for (place, entry) in order.iter().enumerate() {
        places.entry(clash_key(entry)).or_insert(place);
    }
    let folders: BTreeSet<String> = items
        .iter()
        .filter(|item| item.path.kind() != DocKind::Request)
        .map(|item| clash_key(item.path.file_stem()))
        .collect();
    let place_of = |path: &DocPath| {
        if places.is_empty() {
            return None;
        }
        let without_ending = || {
            let stem = clash_key(path.file_stem());
            let is_free = path.kind() == DocKind::Request && !folders.contains(&stem);
            is_free.then(|| places.get(&stem)).flatten()
        };
        let place = places.get(&clash_key(&order_entry(path)));
        place.or_else(without_ending).copied()
    };
    let mut keyed: Vec<_> = items
        .into_iter()
        .map(|item| {
            let place = place_of(&item.path).unwrap_or(usize::MAX);
            ((place, item.name.to_lowercase(), item.path.clone()), item)
        })
        .collect();
    keyed.sort_by(|(one, _), (other, _)| one.cmp(other));
    keyed.into_iter().map(|(_, item)| item.path).collect()
}

#[must_use]
pub fn with_placed(
    siblings: Vec<DocPath>,
    path: &DocPath,
    before: Option<&DocPath>,
) -> Vec<DocPath> {
    let mut placed: Vec<DocPath> = siblings.into_iter().filter(|one| one != path).collect();
    let at = before.and_then(|before| placed.iter().position(|one| one == before));
    placed.insert(at.unwrap_or(placed.len()), path.clone());
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(items: &[(&str, &str)]) -> Vec<NamedPath> {
        let items = items.iter();
        items
            .map(|(path, name)| NamedPath {
                path: format!("collections/orders/{path}").parse().unwrap(),
                name: (*name).to_owned(),
            })
            .collect()
    }

    fn order(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| (*entry).to_owned()).collect()
    }

    fn shown(items: &[(&str, &str)], entries: &[&str]) -> Vec<String> {
        let sorted = in_order(named(items), &order(entries));
        sorted.iter().map(order_entry).collect()
    }

    const ITEMS: [(&str, &str); 4] = [
        ("b.yaml", "Bravo"),
        ("a.yaml", "alpha"),
        ("c.yaml", "Charlie"),
        ("b/folder.yaml", "Zulu"),
    ];

    #[test]
    fn what_is_not_listed_comes_last_by_name() {
        assert_eq!(shown(&ITEMS, &[]), ["a.yaml", "b.yaml", "c.yaml", "b"]);
        assert_eq!(
            shown(&ITEMS, &["b", "c.yaml"]),
            ["b", "c.yaml", "a.yaml", "b.yaml"]
        );
    }

    #[test]
    fn names_without_a_file_and_repeated_names_are_passed_over() {
        assert_eq!(
            shown(
                &ITEMS,
                &["gone.yaml", "c.yaml", "b", "c.yaml", "", "a.yaml"]
            ),
            ["c.yaml", "b", "a.yaml", "b.yaml"]
        );
    }

    #[test]
    fn a_name_typed_by_hand_may_leave_out_the_ending_and_the_case() {
        assert_eq!(
            shown(&ITEMS, &["C", "b"]),
            ["c.yaml", "b", "a.yaml", "b.yaml"]
        );
        let listed: DocPath = "collections/orders/c.yaml".parse().unwrap();
        assert!(is_listed(&order(&["C.yaml"]), &listed));
        assert!(!is_listed(&order(&["d.yaml"]), &listed));
    }

    #[test]
    fn an_item_goes_before_another_or_to_the_end() {
        let paths: Vec<DocPath> = named(&ITEMS).into_iter().map(|item| item.path).collect();
        let placed = |before: Option<&DocPath>| {
            let placed = with_placed(paths.clone(), &paths[2], before);
            placed.iter().map(order_entry).collect::<Vec<_>>()
        };
        assert_eq!(placed(Some(&paths[0])), ["c.yaml", "b.yaml", "a.yaml", "b"]);
        assert_eq!(placed(None), ["b.yaml", "a.yaml", "b", "c.yaml"]);
        assert_eq!(placed(Some(&paths[2])), ["b.yaml", "a.yaml", "b", "c.yaml"]);
    }
}
