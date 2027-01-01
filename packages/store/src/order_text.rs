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
    let reads_as_wanted =
        |changed: &String| yaml::read_document(kind, changed).is_ok_and(|read| read == *wanted);
    let changed = with_the_lines_moved(text, order).filter(reads_as_wanted);
    changed.or_else(|| with_order(text, order).filter(reads_as_wanted))
}

fn order_of(document: &Document) -> Option<&[String]> {
    match document {
        Document::Workspace(workspace) => Some(&workspace.order),
        Document::Collection(group) | Document::Folder(group) => Some(&group.order),
        Document::Globals(_) | Document::Request(_) | Document::Environment(_) => None,
    }
}

#[derive(Default)]
struct Entry {
    lines_above: String,
    line: String,
}

struct OrderBlock<'a> {
    heading: &'a str,
    entries: Vec<(String, Entry)>,
    lines_below: String,
    length: usize,
}

fn is_an_entry(line: &str) -> bool {
    let line = line.trim();
    line == "-" || line.starts_with("- ")
}

fn is_a_remark(line: &str) -> bool {
    let line = line.trim();
    line.is_empty() || line.starts_with('#')
}

fn remark_beside(heading: &str) -> Option<&str> {
    let value = &heading[KEY.len()..];
    let ends_at = if value.trim_start().starts_with('[') {
        value.find(']')?
    } else {
        0
    };
    let rest = &value[ends_at..];
    rest.find(" #").map(|at| &rest[at + 1..])
}

fn with_an_end(line: &str) -> String {
    let end = if line.ends_with('\n') { "" } else { "\n" };
    format!("{line}{end}")
}

impl<'a> OrderBlock<'a> {
    fn read(heading: &'a str, below: &[&str]) -> Option<Self> {
        let of_a_list = |line: &&&str| is_an_entry(line) || is_a_remark(line);
        let list = &below[..below.iter().take_while(of_a_list).count()];
        let last = list.iter().rposition(|line| is_an_entry(line));
        let length = last.map_or(0, |last| last + 1);
        let belongs = |line: &&&str| is_a_remark(line) && line.starts_with([' ', '\t']);
        let after_the_last = below[length..].iter().take_while(belongs);
        let after_the_last = after_the_last.filter(|line| !line.trim().is_empty());
        let lines_below = after_the_last.copied().map(with_an_end).collect::<Vec<_>>();
        let mut entries = Vec::new();
        let mut entry = Entry::default();
        for line in &below[..length] {
            if is_an_entry(line) {
                let value: [String; 1] = yaml::read(line.trim()).ok()?;
                let [value] = value;
                entry.line = with_an_end(line);
                entries.push((value, std::mem::take(&mut entry)));
            } else {
                entry.lines_above.push_str(line);
            }
        }
        Some(Self {
            heading,
            entries,
            length: length + lines_below.len(),
            lines_below: lines_below.concat(),
        })
    }

    fn written_with(self, order: &[String]) -> Option<String> {
        let mut entries: BTreeMap<String, Entry> = BTreeMap::new();
        let mut left_over = String::new();
        let indent = self.entries.first().map_or("", |(_, entry)| {
            let line = entry.line.as_str();
            &line[..line.len() - line.trim_start().len()]
        });
        let indent = indent.to_owned();
        for (value, mut entry) in self.entries {
            entry
                .lines_above
                .insert_str(0, &std::mem::take(&mut left_over));
            if order.contains(&value) && !entries.contains_key(&value) {
                entries.insert(value, entry);
            } else {
                left_over = entry.lines_above;
            }
        }
        let remark = remark_beside(self.heading);
        let mut list = String::new();
        for value in order {
            let entry = match entries.remove(value) {
                Some(entry) => entry,
                None => Entry {
                    line: format!("{indent}{}", yaml::write(&[value]).ok()?),
                    ..Entry::default()
                },
            };
            list.push_str(&entry.lines_above);
            list.push_str(&entry.line);
        }
        let below = format!("{left_over}{}", self.lines_below);
        let is_gone = order.is_empty() && remark.is_none() && below.trim().is_empty();
        if is_gone {
            return Some(String::new());
        }
        let empty = if order.is_empty() { " []" } else { "" };
        let remark = remark.map_or_else(|| "\n".to_owned(), |remark| format!(" {remark}"));
        Some(format!("{KEY}{empty}{remark}{list}{below}"))
    }
}

fn with_the_lines_moved(text: &str, order: &[String]) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let start = lines.iter().position(|line| line.starts_with(KEY))?;
    let block = OrderBlock::read(lines[start], &lines[start + 1..])?;
    let (before, after) = (&lines[..start], &lines[start + 1 + block.length..]);
    let (before, after) = (before.concat(), after.concat());
    Some(format!("{before}{}{after}", block.written_with(order)?))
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
    fn a_remark_in_the_list_stays_with_its_entry() {
        let text = "name: Orders
order: # the team agreed
  # smoke tests first, please keep
  - list.yaml # must run before create

  # slow
  - \"create.yaml\"
  - gone.yaml # old
  # the end of the list
scripts: {}
";
        let new = changed(text, &["new.yaml", "create.yaml", "list.yaml"]).unwrap();
        let expected = "name: Orders
order: # the team agreed
  - new.yaml

  # slow
  - \"create.yaml\"
  # smoke tests first, please keep
  - list.yaml # must run before create
  # the end of the list
scripts: {}
";
        assert_eq!(new, expected);
        let without_the_first = changed(text, &["create.yaml"]).unwrap();
        assert!(
            without_the_first.contains("  # smoke tests first, please keep\n\n  # slow\n"),
            "{without_the_first}"
        );
        let empty = changed(text, &[]).unwrap();
        for remark in [
            "# the team agreed",
            "# smoke tests",
            "# slow",
            "# the end of",
        ] {
            assert!(empty.contains(remark), "{empty}");
        }
    }

    #[test]
    fn a_remark_beside_a_list_on_one_line_stays() {
        let new = changed("name: A\norder: [a.yaml, b.yaml] # ours\n", &["b.yaml"]).unwrap();
        assert_eq!(new, "name: A\norder: # ours\n- b.yaml\n");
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
