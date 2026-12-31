use std::cmp::Ordering;
use std::collections::HashSet;

use gpui_kit::SharedString;
use pirap_domain::FilesLayout;

use super::changes::{ChangedFile, ChangedFiles, FilePath, Side};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RowKey {
    Side(Side),
    Folder(Side, SharedString),
    File(Side, FilePath),
    More(Side),
    Drafts,
}

impl RowKey {
    fn side(&self) -> Option<Side> {
        match self {
            Self::Side(side) | Self::Folder(side, _) | Self::File(side, _) | Self::More(side) => {
                Some(*side)
            }
            Self::Drafts => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowKind {
    Side {
        files: usize,
    },
    Folder {
        name: SharedString,
        files: usize,
        is_open: bool,
    },
    File {
        index: usize,
    },
    More {
        files: usize,
    },
    Drafts {
        count: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub key: RowKey,
    pub level: usize,
    pub kind: RowKind,
}

pub type Folded = HashSet<(Side, SharedString)>;

pub fn file_rows(
    files: &ChangedFiles,
    drafts: usize,
    layout: FilesLayout,
    folded: &Folded,
) -> Vec<FileRow> {
    let mut rows = Vec::new();
    if !files.is_empty() {
        if !files.of(Side::Staged).is_empty() {
            add_side(files, Side::Staged, layout, folded, &mut rows);
        }
        add_side(files, Side::Unstaged, layout, folded, &mut rows);
    }
    if drafts > 0 {
        rows.push(FileRow {
            key: RowKey::Drafts,
            level: 0,
            kind: RowKind::Drafts { count: drafts },
        });
    }
    rows
}

fn add_side(
    files: &ChangedFiles,
    side: Side,
    layout: FilesLayout,
    folded: &Folded,
    rows: &mut Vec<FileRow>,
) {
    let not_listed = files.not_listed(side);
    rows.push(FileRow {
        key: RowKey::Side(side),
        level: 0,
        kind: RowKind::Side {
            files: files.total(side),
        },
    });
    let files = files.of(side);
    match layout {
        FilesLayout::List => {
            let all = files.iter().enumerate();
            rows.extend(all.map(|(index, file)| file_row(side, index, file, 0)));
        }
        FilesLayout::Tree => {
            let mut order: Vec<usize> = (0..files.len()).collect();
            order.sort_by(|a, b| in_a_tree(files[*a].path.as_str(), files[*b].path.as_str()));
            let mut tree = Tree {
                files,
                side,
                folded,
                rows,
            };
            tree.add(&order, 0, 0);
        }
    }
    if not_listed > 0 {
        rows.push(FileRow {
            key: RowKey::More(side),
            level: 0,
            kind: RowKind::More { files: not_listed },
        });
    }
}

fn file_row(side: Side, index: usize, file: &ChangedFile, level: usize) -> FileRow {
    FileRow {
        key: RowKey::File(side, file.path.clone()),
        level,
        kind: RowKind::File { index },
    }
}

fn in_a_tree(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        match (a.split_once('/'), b.split_once('/')) {
            (Some((folder, rest)), Some((other, other_rest))) => match folder.cmp(other) {
                Ordering::Equal => (a, b) = (rest, other_rest),
                order => return order,
            },
            (Some(_), None) => return Ordering::Less,
            (None, Some(_)) => return Ordering::Greater,
            (None, None) => return a.cmp(b),
        }
    }
}

struct Tree<'a> {
    files: &'a [ChangedFile],
    side: Side,
    folded: &'a Folded,
    rows: &'a mut Vec<FileRow>,
}

impl<'a> Tree<'a> {
    fn path(&self, index: usize) -> &'a str {
        self.files[index].path.as_str()
    }

    fn folder_end(&self, index: usize, start: usize) -> Option<usize> {
        let slash = self.path(index)[start..].find('/')?;
        Some(start + slash + 1)
    }

    fn shared_end(&self, group: &[usize], start: usize) -> Option<usize> {
        let (first, last) = (*group.first()?, *group.last()?);
        let end = self.folder_end(first, start)?;
        let is_shared = self.path(last)[start..].starts_with(&self.path(first)[start..end]);
        is_shared.then_some(end)
    }

    fn add(&mut self, order: &[usize], start: usize, level: usize) {
        let mut rest = order;
        while let Some(&first) = rest.first() {
            let Some(mut end) = self.folder_end(first, start) else {
                let row = file_row(self.side, first, &self.files[first], level);
                self.rows.push(row);
                rest = &rest[1..];
                continue;
            };
            let prefix = &self.path(first)[start..end];
            let size = rest
                .iter()
                .position(|index| !self.path(*index)[start..].starts_with(prefix))
                .unwrap_or(rest.len());
            let (group, others) = rest.split_at(size);
            rest = others;
            while let Some(deeper) = self.shared_end(group, end) {
                end = deeper;
            }
            let path = SharedString::from(self.path(first)[..end - 1].to_owned());
            let name = SharedString::from(self.path(first)[start..end - 1].to_owned());
            let is_open = !self.folded.contains(&(self.side, path.clone()));
            self.rows.push(FileRow {
                key: RowKey::Folder(self.side, path),
                level,
                kind: RowKind::Folder {
                    name,
                    files: group.len(),
                    is_open,
                },
            });
            if is_open {
                self.add(group, end, level + 1);
            }
        }
    }
}

pub fn parent_of(rows: &[FileRow], index: usize) -> Option<usize> {
    let level = rows.get(index)?.level;
    let above = rows[..index].iter();
    above
        .rev()
        .position(|row| row.level < level)
        .map(|back| index - 1 - back)
}

pub fn nearest_row(key: &RowKey, before: &[FileRow], now: &[FileRow]) -> Option<RowKey> {
    let known: HashSet<&RowKey> = now.iter().map(|row| &row.key).collect();
    if known.contains(key) {
        return Some(key.clone());
    }
    let place = before.iter().position(|row| row.key == *key)?;
    let is_kept = |row: &&FileRow| {
        let is_a_file_or_folder = matches!(row.key, RowKey::File(..) | RowKey::Folder(..));
        is_a_file_or_folder && row.key.side() == key.side() && known.contains(&row.key)
    };
    let below = before[place + 1..].iter().find(is_kept);
    let kept = below.or_else(|| before[..place].iter().rev().find(is_kept));
    kept.or_else(|| now.first()).map(|row| row.key.clone())
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::screens::git::model::ChangeKind;

    fn changed(paths: &[&str]) -> Vec<ChangedFile> {
        paths
            .iter()
            .map(|path| ChangedFile {
                path: FilePath::new((*path).to_owned()),
                kind: ChangeKind::Modified,
                renamed_from: None,
            })
            .collect()
    }

    fn drawn(rows: &[FileRow]) -> Vec<String> {
        rows.iter()
            .map(|row| {
                let indent = "  ".repeat(row.level);
                match (&row.key, &row.kind) {
                    (RowKey::Side(side), RowKind::Side { files }) => format!("{side:?} {files}"),
                    (
                        _,
                        RowKind::Folder {
                            name,
                            files,
                            is_open,
                        },
                    ) => {
                        let count = if *is_open {
                            String::new()
                        } else {
                            format!(" {files}")
                        };
                        format!("{indent}{name}/{count}")
                    }
                    (RowKey::File(_, path), _) => format!("{indent}{}", path.name()),
                    (_, kind) => format!("{kind:?}"),
                }
            })
            .collect()
    }

    fn tree(paths: &[&str], folded: &[&str]) -> Vec<String> {
        let files = ChangedFiles::new(Vec::new(), changed(paths));
        let folded = folded
            .iter()
            .map(|path| (Side::Unstaged, SharedString::from((*path).to_owned())))
            .collect();
        let mut rows = drawn(&file_rows(&files, 0, FilesLayout::Tree, &folded));
        rows.remove(0);
        rows
    }

    #[test]
    fn folders_come_first_and_a_lonely_folder_joins_its_parent() {
        let rows = tree(
            &[
                ".gitignore",
                "pirap/environments/staging.yaml",
                "pirap/environments/dev.yaml",
            ],
            &[],
        );
        assert_eq!(
            rows,
            [
                "pirap/environments/",
                "  dev.yaml",
                "  staging.yaml",
                ".gitignore"
            ]
        );
        let rows = tree(
            &[
                "pirap/collections/old-cart.yaml",
                "pirap/collections/orders/create-order.yaml",
            ],
            &[],
        );
        assert_eq!(
            rows,
            [
                "pirap/collections/",
                "  orders/",
                "    create-order.yaml",
                "  old-cart.yaml",
            ]
        );
    }

    #[test]
    fn a_name_that_starts_like_another_is_its_own_folder() {
        let rows = tree(&["src2/b", "src/a", "src-old/c", "src/d", "src3"], &[]);
        assert_eq!(
            rows,
            [
                "src/", "  a", "  d", "src-old/", "  c", "src2/", "  b", "src3"
            ]
        );
        let rows = tree(&["a/src/x", "a/src2/y"], &[]);
        assert_eq!(rows, ["a/", "  src/", "    x", "  src2/", "    y"]);
    }

    #[test]
    fn a_file_and_a_folder_can_have_one_name() {
        assert_eq!(
            tree(&["a", "a/b", "a/a/c"], &[]),
            ["a/", "  a/", "    c", "  b", "a"]
        );
    }

    #[test]
    fn names_in_any_script_are_cut_at_the_slash() {
        let rows = tree(&["งาน/ย่อย/ร่าง.yaml", "งาน/é.yaml", "日本/x"], &[]);
        assert_eq!(
            rows,
            ["งาน/", "  ย่อย/", "    ร่าง.yaml", "  é.yaml", "日本/", "  x"]
        );
    }

    #[test]
    fn a_closed_folder_counts_every_file_in_it() {
        let paths = ["a/b/c/1", "a/b/2", "a/3", "4"];
        assert_eq!(tree(&paths, &["a"]), ["a/ 3", "4"]);
        assert_eq!(tree(&paths, &["a/b"]), ["a/", "  b/ 2", "  3", "4"]);
        assert_eq!(tree(&paths, &["b"]), tree(&paths, &[]));
    }

    #[test]
    fn a_folder_that_is_closed_on_one_side_stays_open_on_the_other() {
        let files = ChangedFiles::new(changed(&["a/1"]), changed(&["a/2"]));
        let folded = Folded::from([(Side::Staged, "a".into())]);
        let rows = file_rows(&files, 2, FilesLayout::Tree, &folded);
        assert_eq!(
            drawn(&rows),
            [
                "Staged 1",
                "a/ 1",
                "Unstaged 1",
                "a/",
                "  2",
                "Drafts { count: 2 }"
            ]
        );
    }

    #[test]
    fn a_list_is_flat_and_in_the_order_of_the_paths() {
        let files = ChangedFiles::new(Vec::new(), changed(&["b/1", "a", "a/2"]));
        let rows = file_rows(&files, 0, FilesLayout::List, &Folded::new());
        assert_eq!(drawn(&rows), ["Unstaged 3", "a", "2", "1"]);
        let none = ChangedFiles::default();
        assert!(file_rows(&none, 0, FilesLayout::List, &Folded::new()).is_empty());
        let staged = ChangedFiles::new(changed(&["a"]), Vec::new());
        let rows = file_rows(&staged, 0, FilesLayout::List, &Folded::new());
        assert_eq!(drawn(&rows), ["Staged 1", "a", "Unstaged 0"]);
    }

    #[test]
    fn a_side_that_is_cut_says_how_many_files_are_missing() {
        let files = ChangedFiles::new(Vec::new(), changed(&["a", "b"])).with_more(0, 7);
        let rows = file_rows(&files, 0, FilesLayout::Tree, &Folded::new());
        assert_eq!(drawn(&rows), ["Unstaged 9", "a", "b", "More { files: 7 }"]);
    }

    #[test]
    fn a_row_finds_its_folder() {
        let files = ChangedFiles::new(Vec::new(), changed(&["a/b/1", "a/2", "3"]));
        let rows = file_rows(&files, 0, FilesLayout::Tree, &Folded::new());
        let parents: Vec<_> = (0..rows.len()).map(|row| parent_of(&rows, row)).collect();
        assert_eq!(parents, [None, None, Some(1), Some(2), Some(1), None]);
    }

    #[test]
    fn the_next_file_takes_the_place_of_one_that_moved() {
        let rows = |staged: &[&str], unstaged: &[&str]| {
            let files = ChangedFiles::new(changed(staged), changed(unstaged));
            file_rows(&files, 0, FilesLayout::List, &Folded::new())
        };
        let key = |path: &str| RowKey::File(Side::Unstaged, FilePath::new(path.to_owned()));
        let before = rows(&["s"], &["a", "b", "c"]);
        let nearest = |path: &str, now: &[FileRow]| nearest_row(&key(path), &before, now);
        assert_eq!(nearest("a", &before), Some(key("a")));
        assert_eq!(
            nearest("a", &rows(&["a", "s"], &["b", "c"])),
            Some(key("b"))
        );
        assert_eq!(
            nearest("c", &rows(&["c", "s"], &["a", "b"])),
            Some(key("b"))
        );
        let all = rows(&["a", "b", "c", "s"], &[]);
        assert_eq!(nearest("b", &all), Some(RowKey::Side(Side::Staged)));
        assert_eq!(nearest("b", &[]), None);
    }

    #[test]
    fn ten_thousand_files_take_no_time() {
        let paths: Vec<String> = (0..10_000)
            .map(|index| {
                format!(
                    "pirap/collections/{}/{}/{index}.yaml",
                    index % 977,
                    index % 13
                )
            })
            .collect();
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let files = ChangedFiles::new(changed(&paths), changed(&paths));
        let (done, is_done) = channel();
        thread::spawn(move || {
            let rows = file_rows(&files, 1, FilesLayout::Tree, &Folded::new());
            let _ = done.send(rows);
        });
        let rows = is_done.recv_timeout(Duration::from_secs(1));
        let rows = rows.expect("the rows are there within a second");
        let shown = rows
            .iter()
            .filter(|row| matches!(row.kind, RowKind::File { .. }));
        assert_eq!(shown.count(), 20_000);
    }
}
