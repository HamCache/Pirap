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

impl Found {
    pub fn has_no_name(&self) -> bool {
        self.name.is_empty()
    }
}

struct Texts<'a> {
    name: &'a str,
    url: &'a str,
}

struct Searchable {
    path: DocPath,
    method: Option<String>,
    name: String,
    url: String,
    inside: Vec<Arc<str>>,
    name_in_lower_case: String,
    url_in_lower_case: String,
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

impl Texts<'_> {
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

fn name_or<'a>(name: &'a str, no_name: &'a str) -> &'a str {
    if name.is_empty() { no_name } else { name }
}

impl Searchable {
    fn texts<'a>(&'a self, no_name: &'a str) -> Texts<'a> {
        Texts {
            name: name_or(&self.name_in_lower_case, no_name),
            url: &self.url_in_lower_case,
        }
    }

    fn without_secrets(&self, privacy: &Privacy, no_name: &str, words: &[&str]) -> Option<Found> {
        let hide = |text: &str| privacy.hide(None, text).to_string();
        let (name, url) = (hide(&self.name), hide(&self.url));
        let (name_in_lower_case, url_in_lower_case) = (name.to_lowercase(), url.to_lowercase());
        let texts = Texts {
            name: name_or(&name_in_lower_case, no_name),
            url: &url_in_lower_case,
        };
        texts.matches_all(words)?;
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
        self.search_with_words_for_no_name(text, "", limit)
    }

    pub fn search_with_words_for_no_name(
        &self,
        text: &str,
        no_name: &str,
        limit: usize,
    ) -> Vec<Found> {
        let index = self.search_index();
        let privacy = self.privacy();
        let opened = self.state().workspace.opened_last_first.clone();
        let no_name = no_name.to_lowercase();
        let text = text.to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut found: Vec<_> = index
            .iter()
            .filter_map(|one| {
                let texts = one.texts(&no_name);
                let rank = texts.matches_all(&words)?;
                let opened = opened.iter().position(|path| *path == one.path);
                let place = (rank, opened.unwrap_or(usize::MAX), texts.name, &one.path);
                Some((place, one))
            })
            .collect();
        found.sort_unstable_by_key(|(place, _)| *place);
        found
            .into_iter()
            .filter_map(|((_, opened, ..), one)| {
                let found = one.without_secrets(&privacy, &no_name, &words)?;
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
        let is_named = !matches!(document, Document::Request(request) if request.name.is_empty());
        let name = if path.is_unsaved() && !is_named {
            String::new()
        } else {
            document.title(path).to_owned()
        };
        Some(Searchable {
            path: path.clone(),
            method,
            inside: self.titles_around(path, titles),
            name_in_lower_case: name.to_lowercase(),
            url_in_lower_case: url.to_lowercase(),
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
