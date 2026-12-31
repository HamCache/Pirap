use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use pirap_domain::{DocPath, Document};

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

struct Texts {
    name: String,
    url: String,
}

struct Searchable {
    path: DocPath,
    method: Option<String>,
    name: String,
    url: String,
    inside: Vec<Arc<str>>,
    texts: Texts,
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

impl Texts {
    fn new(name: &str, url: &str) -> Self {
        Self {
            name: name.to_lowercase(),
            url: url.to_lowercase(),
        }
    }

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

impl Searchable {
    fn without_secrets(&self, privacy: &Privacy, words: &[&str]) -> Option<Found> {
        let hide = |text: &str| privacy.hide(None, text).to_string();
        let (name, url) = (hide(&self.name), hide(&self.url));
        Texts::new(&name, &url).matches_all(words)?;
        Some(Found {
            path: self.path.clone(),
            kind: match &self.method {
                Some(method) => FoundKind::Request {
                    method: hide(method),
                    url,
                },
                None => FoundKind::Environment,
            },
            name,
            inside: self.inside.iter().map(|title| hide(title)).collect(),
            was_opened: false,
        })
    }
}

impl WorkspaceSession {
    pub fn search(&self, text: &str, limit: usize) -> Vec<Found> {
        let index = self.search_index();
        let privacy = self.privacy();
        let opened = self.state().workspace.opened_last_first.clone();
        let text = text.to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut found: Vec<_> = index
            .iter()
            .filter_map(|one| {
                let rank = one.texts.matches_all(&words)?;
                let opened = opened.iter().position(|path| *path == one.path);
                let place = (
                    rank,
                    opened.unwrap_or(usize::MAX),
                    &one.texts.name,
                    &one.path,
                );
                Some((place, one))
            })
            .collect();
        found.sort_unstable_by_key(|(place, _)| *place);
        found
            .into_iter()
            .filter_map(|((_, opened, ..), one)| {
                let found = one.without_secrets(&privacy, &words)?;
                Some(Found {
                    was_opened: opened != usize::MAX,
                    ..found
                })
            })
            .take(limit)
            .collect()
    }

    fn search_index(&self) -> Arc<Vec<Searchable>> {
        let mut kept = lock(&self.search_index.0);
        let state = self.state();
        let version = state.secrets_version;
        if let Some((of, index)) = &*kept
            && *of == version
        {
            return index.clone();
        }
        let index = Arc::new(state.searchable());
        drop(state);
        *kept = Some((version, index.clone()));
        index
    }
}

impl State {
    fn searchable(&self) -> Vec<Searchable> {
        let known = self.documents.keys().chain(self.drafts.keys());
        let known: BTreeSet<&DocPath> = known.collect();
        let mut titles = Titles::default();
        known
            .into_iter()
            .filter_map(|path| self.searchable_item(path, &mut titles))
            .collect()
    }

    fn searchable_item(&self, path: &DocPath, titles: &mut Titles) -> Option<Searchable> {
        let document = self.sheet(path)?.document;
        let (method, url) = match document {
            Document::Request(request) => (Some(request.method.clone()), request.url.clone()),
            Document::Environment(_) => (None, String::new()),
            _ => return None,
        };
        let name = document.title(path).to_owned();
        Some(Searchable {
            path: path.clone(),
            method,
            inside: self.titles_around(path, titles),
            texts: Texts::new(&name, &url),
            name,
            url,
        })
    }

    fn titles_around(&self, path: &DocPath, titles: &mut Titles) -> Vec<Arc<str>> {
        if let Some(titles) = titles.get(path.directory()) {
            return titles.clone();
        }
        let title = |group: &DocPath| {
            let document = self.sheet(group).map(|sheet| sheet.document);
            let title = document.map_or(group.file_stem(), |document| document.title(group));
            Arc::from(title)
        };
        let around: Vec<Arc<str>> = path.groups_around().iter().rev().map(title).collect();
        titles.insert(path.directory().to_owned(), around.clone());
        around
    }
}

type Titles = HashMap<String, Vec<Arc<str>>>;
