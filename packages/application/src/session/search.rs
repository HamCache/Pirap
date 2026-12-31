use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use pirap_domain::{DocKind, DocPath, Document};

use super::{State, WorkspaceSession};
use crate::lock;
use crate::privacy::Privacy;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoundKind {
    Request { method: String, url: String },
    Environment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: DocPath,
    pub kind: FoundKind,
    pub name: String,
    pub inside: Vec<String>,
    pub was_opened: bool,
}

struct Searchable {
    found: Found,
    name: String,
    url: String,
}

#[derive(Default)]
pub(super) struct SearchIndex(Mutex<Option<(u64, Arc<Vec<Searchable>>)>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    StartOfTheName,
    StartOfAWord,
    InTheName,
    InTheUrl,
}

impl Searchable {
    fn matches(&self, word: &str) -> Option<Match> {
        if self.name.starts_with(word) {
            return Some(Match::StartOfTheName);
        }
        let starts_a_word = |(at, _): (usize, &str)| {
            let before = self.name[..at].chars().next_back();
            before.is_none_or(|before| !before.is_alphanumeric())
        };
        if self.name.match_indices(word).any(starts_a_word) {
            Some(Match::StartOfAWord)
        } else if self.name.contains(word) {
            Some(Match::InTheName)
        } else if self.url.contains(word) {
            Some(Match::InTheUrl)
        } else {
            None
        }
    }

    fn matches_all(&self, words: &[&str]) -> Option<Match> {
        words
            .iter()
            .map(|word| self.matches(word))
            .collect::<Option<Vec<_>>>()
            .map(|all| all.into_iter().max().unwrap_or(Match::StartOfTheName))
    }
}

impl WorkspaceSession {
    pub fn search(&self, text: &str, limit: usize) -> Vec<Found> {
        let index = self.search_index();
        let opened = self.state().workspace.opened_last_first.clone();
        let text = text.to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut found: Vec<_> = index
            .iter()
            .filter_map(|one| {
                let rank = one.matches_all(&words)?;
                let opened = opened.iter().position(|path| *path == one.found.path);
                Some((rank, opened.unwrap_or(usize::MAX), &one.name, one))
            })
            .collect();
        let by_rank = |one: &(Match, usize, &String, &Searchable)| (one.0, one.1);
        found.sort_by(|one, other| {
            let names = || (one.2, &one.3.found.path).cmp(&(other.2, &other.3.found.path));
            by_rank(one).cmp(&by_rank(other)).then_with(names)
        });
        let first = found.into_iter().take(limit);
        first
            .map(|(_, opened, _, one)| Found {
                was_opened: opened != usize::MAX,
                ..one.found.clone()
            })
            .collect()
    }

    fn search_index(&self) -> Arc<Vec<Searchable>> {
        let mut kept = lock(&self.search_index.0);
        loop {
            let source = self.state().privacy_source();
            let version = source.version;
            if let Some((of, index)) = &*kept
                && *of == version
            {
                return index.clone();
            }
            let privacy = self.privacy_from(source);
            let state = self.state();
            if state.secrets_version == version {
                let index = Arc::new(state.searchable(&privacy));
                *kept = Some((version, index.clone()));
                return index;
            }
        }
    }
}

impl State {
    fn searchable(&self, privacy: &Privacy) -> Vec<Searchable> {
        let known = self.documents.keys().chain(self.drafts.keys());
        let known: BTreeSet<&DocPath> = known.collect();
        known
            .into_iter()
            .filter_map(|path| self.searchable_item(path, privacy))
            .collect()
    }

    fn searchable_item(&self, path: &DocPath, privacy: &Privacy) -> Option<Searchable> {
        let document = self.sheet(path)?.document;
        let kind = match document {
            Document::Request(request) => FoundKind::Request {
                method: request.method.clone(),
                url: privacy.hide(None, &request.url).to_string(),
            },
            Document::Environment(_) if path.kind() == DocKind::Environment => {
                FoundKind::Environment
            }
            _ => return None,
        };
        let title = |path: &DocPath| {
            let document = self.sheet(path).map(|sheet| sheet.document);
            let title = document.map_or(path.file_stem(), |document| document.title(path));
            privacy.hide(None, title).to_string()
        };
        let name = title(path);
        let around = path.groups_around();
        Some(Searchable {
            name: name.to_lowercase(),
            url: match &kind {
                FoundKind::Request { url, .. } => url.to_lowercase(),
                FoundKind::Environment => String::new(),
            },
            found: Found {
                path: path.clone(),
                kind,
                name,
                inside: around.iter().rev().map(title).collect(),
                was_opened: false,
            },
        })
    }
}
