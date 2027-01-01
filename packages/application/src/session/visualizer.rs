use std::collections::BTreeSet;
use std::ops::Range;

use pirap_domain::{Actor, Address, Redactor, SecretValue};

use super::scripts::Scripting;
use super::{SessionError, WorkspaceSession};
use crate::lock;
use crate::ports::{PageAnswer, PageHost, PageScript, ScriptPlace, Visual, VisualPage};
use crate::sending::DrawnByScript;

const MOST_QUESTIONS: usize = 50;
const MOST_BYTES_BEFORE_AN_ADDRESS: usize = 4 * 1024;
const MOST_BYTES_OF_AN_ADDRESS: usize = 2 * 1024;
const MOST_BYTES_OF_TAGS: usize = 256 * 1024 * 1024;
const OPEN_ONLY_TO_WHAT_IS_INSIDE: &str = "default-src 'none'; form-action 'none'; base-uri 'none'";
const WHAT_A_HOST_MAY_GIVE: [(&str, &str); 6] = [
    ("script-src", "'unsafe-inline'"),
    ("style-src", "'unsafe-inline'"),
    ("img-src", "data:"),
    ("font-src", "data:"),
    ("connect-src", ""),
    ("media-src", ""),
];
const NAMES_OF_LETTERS_IN_HTML: [(char, &str); 7] = [
    ('&', "&amp;"),
    ('<', "&lt;"),
    ('>', "&gt;"),
    ('"', "&quot;"),
    ('\'', "&#x27;"),
    ('`', "&#x60;"),
    ('=', "&#x3D;"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageResource {
    Script,
    Style,
    Image,
    Media,
    Data,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostQuestion {
    pub host: PageHost,
    pub path: String,
    pub resource: PageResource,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageAccess {
    pub allowed: BTreeSet<PageHost>,
    pub denied: BTreeSet<PageHost>,
    pub waiting: Vec<HostQuestion>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PageAnswerError {
    #[error("only the user can say which host a page may reach")]
    NotTheUser,
    #[error(transparent)]
    Session(#[from] SessionError),
}

impl PageAccess {
    pub fn policy(&self) -> String {
        let given = WHAT_A_HOST_MAY_GIVE.iter().filter_map(|(name, inside)| {
            let hosts = self.allowed.iter().map(PageHost::origin);
            let sources: Vec<&str> = std::iter::once(*inside)
                .chain(hosts)
                .filter(|source| !source.is_empty())
                .collect();
            (!sources.is_empty()).then(|| format!("; {name} {}", sources.join(" ")))
        });
        given.fold(OPEN_ONLY_TO_WHAT_IS_INSIDE.to_owned(), |policy, more| {
            policy + &more
        })
    }

    pub fn document(&self, page: &VisualPage) -> String {
        let data = serde_json::Value::from(page.data.as_str()).to_string();
        let data = data
            .replace('<', "\\u003c")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        format!(
            "<!doctype html><meta charset=\"utf-8\">\
             <meta http-equiv=\"Content-Security-Policy\" content=\"{}\">\
             <script>globalThis.pm = {{ getData: (callback) => callback(null, JSON.parse({data})) }};\
             </script>{}",
            self.policy(),
            page.html,
        )
    }
}

impl DrawnByScript {
    pub fn script(&self) -> PageScript {
        PageScript {
            document: self.place.document.clone(),
            moment: self.place.moment,
        }
    }
}

impl Scripting<'_> {
    pub(super) fn keep_visual(&self, place: &ScriptPlace, visual: Option<Visual>) {
        let Some(visual) = visual else {
            return;
        };
        lock(&self.report).visual = match visual {
            Visual::Cleared => None,
            visual => Some(DrawnByScript {
                place: place.clone(),
                visual,
            }),
        };
    }

    pub(super) fn hidden_visual(&self, drawn: DrawnByScript) -> DrawnByScript {
        let (finder, sources) = {
            let state = self.session.state();
            (state.finder.clone(), state.secret_sources())
        };
        let mut secrets = self.secrets();
        secrets.extend(sources.secrets(&finder));
        let in_html = secrets.iter().map(as_in_html).collect::<Vec<_>>();
        secrets.extend(in_html);
        let used = Redactor::new(&secrets);
        let privacy = self.session.privacy();
        let hide = |text: String| {
            let text = used.redact(&text);
            privacy.hide_in_a_page(text.as_str()).to_string()
        };
        DrawnByScript {
            visual: drawn.visual.with_hidden(hide),
            ..drawn
        }
    }
}

fn as_in_html(secret: &SecretValue) -> SecretValue {
    let mut written = String::new();
    for letter in secret.expose().chars() {
        match (NAMES_OF_LETTERS_IN_HTML.iter()).find(|(known, _)| *known == letter) {
            Some((_, name)) => written.push_str(name),
            None => written.push(letter),
        }
    }
    SecretValue::new(written)
}

impl WorkspaceSession {
    pub fn page_answers(&self) -> Result<BTreeSet<PageAnswer>, SessionError> {
        Ok(self.app.store.page_answers(&self.root)?)
    }

    pub fn page_access(
        &self,
        script: &PageScript,
        page: &VisualPage,
    ) -> Result<PageAccess, SessionError> {
        let mut access = PageAccess::default();
        for answer in self.page_answers()? {
            if answer.script != *script {
                continue;
            }
            if answer.template != page.template {
                self.take_back_a_page_answer(script, &answer.host)?;
                continue;
            }
            if answer.is_allowed {
                access.allowed.insert(answer.host);
            } else {
                access.denied.insert(answer.host);
            }
        }
        access.waiting = hosts_named_in(&page.html)
            .into_iter()
            .filter(|asked| {
                !access.allowed.contains(&asked.host) && !access.denied.contains(&asked.host)
            })
            .collect();
        Ok(access)
    }

    pub fn answer_for_a_page(
        &self,
        actor: &Actor,
        script: &PageScript,
        page: &VisualPage,
        host: &PageHost,
        is_allowed: bool,
    ) -> Result<(), PageAnswerError> {
        if *actor != Actor::User {
            return Err(PageAnswerError::NotTheUser);
        }
        let answer = PageAnswer {
            script: script.clone(),
            template: page.template,
            host: host.clone(),
            is_allowed,
        };
        let kept = self.app.store.answer_for_a_page(&self.root, answer);
        Ok(kept.map_err(SessionError::from)?)
    }

    pub fn take_back_a_page_answer(
        &self,
        script: &PageScript,
        host: &PageHost,
    ) -> Result<(), SessionError> {
        let store = &self.app.store;
        Ok(store.take_back_a_page_answer(&self.root, script, host)?)
    }
}

fn hosts_named_in(html: &str) -> Vec<HostQuestion> {
    let mut questions: Vec<HostQuestion> = Vec::new();
    let (mut looked_to, mut read_to) = (0, 0);
    let mut last_tag = None;
    let mut bytes_of_tags_left = MOST_BYTES_OF_TAGS;
    for (slashes, _) in html.match_indices("//") {
        if slashes < read_to {
            continue;
        }
        let written = address_around(html, slashes);
        let opened = html[looked_to..written.start].rfind('<');
        last_tag = opened.map(|at| looked_to + at + 1).or(last_tag);
        (looked_to, read_to) = (written.start, written.end);
        if written.len() > MOST_BYTES_OF_AN_ADDRESS {
            continue;
        }
        let near = last_tag.filter(|tag| written.start - tag < MOST_BYTES_BEFORE_AN_ADDRESS);
        let tag = near.map(|tag| &html[tag..written.start]);
        let Some(left) = bytes_of_tags_left.checked_sub(tag.map_or(0, str::len)) else {
            break;
        };
        bytes_of_tags_left = left;
        if let Some(resource) = resource_after(&html[..written.start], tag)
            && let Some(question) = question_about(&html[written], resource)
            && questions.iter().all(|known| known.host != question.host)
        {
            questions.push(question);
            if questions.len() == MOST_QUESTIONS {
                break;
            }
        }
    }
    questions
}

fn question_about(typed: &str, resource: PageResource) -> Option<HostQuestion> {
    let url = if typed.starts_with("//") {
        format!("https:{typed}")
    } else {
        typed.to_owned()
    };
    Some(HostQuestion {
        host: PageHost::of(&url).ok()?,
        path: Address::of(&url).ok()?.path,
        resource,
    })
}

fn address_around(html: &str, slashes: usize) -> Range<usize> {
    let before = &html.as_bytes()[..slashes];
    let scheme = ["https:", "http:"].into_iter().find(|scheme| {
        let start = before.len().checked_sub(scheme.len());
        start.is_some_and(|start| before[start..].eq_ignore_ascii_case(scheme.as_bytes()))
    });
    let ends_it = |letter: char| letter.is_whitespace() || "\"'`)<>\\,".contains(letter);
    let length = html[slashes..].find(ends_it);
    let end = length.map_or(html.len(), |length| slashes + length);
    slashes - scheme.map_or(0, str::len)..end
}

fn resource_after(before: &str, tag: Option<&str>) -> Option<PageResource> {
    let code = before.trim_end_matches(|letter: char| {
        letter.is_whitespace() || matches!(letter, '"' | '\'' | '`')
    });
    for (opening, resource) in [
        ("url(", PageResource::Style),
        ("@import", PageResource::Style),
        ("fetch(", PageResource::Data),
        ("import(", PageResource::Script),
    ] {
        if code.ends_with(opening) {
            return Some(resource);
        }
    }
    let tag = tag?;
    let value = ["=\"", "='"]
        .iter()
        .filter_map(|sign| tag.rfind(sign))
        .max();
    let sign = value.or_else(|| tag.rfind('='))?;
    let attribute = tag[..sign].split_ascii_whitespace().next_back()?;
    let name = tag.split_ascii_whitespace().next()?;
    match (
        name.to_ascii_lowercase().as_str(),
        attribute.to_ascii_lowercase().as_str(),
    ) {
        ("script", "src") => Some(PageResource::Script),
        ("link", "href") => Some(PageResource::Style),
        ("img", "src" | "srcset") | (_, "poster") | ("image", "href") => Some(PageResource::Image),
        ("video" | "audio" | "source" | "track", "src" | "srcset") => Some(PageResource::Media),
        _ => None,
    }
}
