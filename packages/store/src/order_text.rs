use std::collections::BTreeMap;

use pirap_domain::{DocKind, Document};

use crate::yaml;

const KEY: &str = "order:";

pub(crate) fn with_only_the_order_changed(
    kind: DocKind,
    text: &str,
    wanted: &Document,
) -> Option<String> {
    let order = order_of(wanted)?;
    let changed = with_order(text, order)?;
    let read = yaml::read_document(kind, &changed).ok()?;
    (read == *wanted).then_some(changed)
}

fn order_of(document: &Document) -> Option<&[String]> {
    match document {
        Document::Workspace(workspace) => Some(&workspace.order),
        Document::Collection(group) | Document::Folder(group) => Some(&group.order),
        Document::Globals(_) | Document::Request(_) | Document::Environment(_) => None,
    }
}

fn with_order(text: &str, order: &[String]) -> Option<String> {
    let block = if order.is_empty() {
        String::new()
    } else {
        yaml::write(&BTreeMap::from([("order", order)])).ok()?
    };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let Some(start) = lines.iter().position(|line| line.starts_with(KEY)) else {
        let end = if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        return Some(format!("{text}{end}{block}"));
    };
    let belongs = |line: &&&str| line.starts_with(['-', ' ', '\t']) && !line.trim().is_empty();
    let below = &lines[start + 1..];
    let length = below.iter().take_while(belongs).count();
    let before = lines[..start].concat();
    let after = below[length..].concat();
    Some(format!("{before}{block}{after}"))
}

#[cfg(test)]
mod tests {
    use pirap_domain::Group;

    use super::*;

    const BY_HAND: &str = "pirap: 1
# the team of orders
name: Orders
order: # typed by hand
  - a.yaml
  - \"b.yaml\"
scripts:
  before_request: |
    order: 1

# the end
";

    fn changed(text: &str, order: &[&str]) -> Option<String> {
        let Document::Collection(group) = yaml::read_document(DocKind::Collection, text).unwrap()
        else {
            panic!("a collection is read");
        };
        let order = order.iter().map(|entry| (*entry).to_owned()).collect();
        let wanted = Document::Collection(Group { order, ..group });
        with_only_the_order_changed(DocKind::Collection, text, &wanted)
    }

    #[test]
    fn a_new_order_leaves_every_other_line_as_it_was_typed() {
        let new = changed(BY_HAND, &["b.yaml", "1.10", "no"]).unwrap();
        let (before, rest) = new.split_once("order:").unwrap();
        assert_eq!(before, "pirap: 1\n# the team of orders\nname: Orders\n");
        assert!(
            rest.ends_with(BY_HAND.split_once("scripts:").unwrap().1),
            "{new}"
        );
        assert_eq!(changed(&new, &[]).unwrap(), changed(BY_HAND, &[]).unwrap());
    }

    #[test]
    fn an_order_is_added_at_the_end_of_a_file_without_one() {
        let new = changed("pirap: 1\nname: Orders # ours", &["a.yaml"]).unwrap();
        assert_eq!(new, "pirap: 1\nname: Orders # ours\norder:\n- a.yaml\n");
    }

    #[test]
    fn a_file_in_another_style_is_left_to_a_whole_save() {
        assert_eq!(changed("{pirap: 1, name: Orders}\n", &["a.yaml"]), None);
    }

    #[test]
    fn a_change_of_more_than_the_order_is_left_to_a_whole_save() {
        let wanted = Document::Collection(Group {
            name: "Others".to_owned(),
            order: vec!["a.yaml".to_owned()],
            ..Group::default()
        });
        let text = with_only_the_order_changed(DocKind::Collection, BY_HAND, &wanted);
        assert_eq!(text, None);
    }
}
