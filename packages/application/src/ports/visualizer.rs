use std::collections::BTreeSet;
use std::fmt;

use pirap_domain::{Address, ContentHash, DocPath, RedactedText};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::ScriptMoment;

pub const MOST_BYTES_OF_A_PAGE: usize = 10 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Visual {
    Page(VisualPage),
    Problem(VisualProblem),
    Cleared,
}

#[derive(Clone, PartialEq, Eq)]
pub struct VisualPage {
    pub html: String,
    pub data: String,
    pub template: ContentHash,
}

impl fmt::Debug for VisualPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VisualPage")
            .field("html_bytes", &self.html.len())
            .field("data_bytes", &self.data.len())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{fault}")]
pub struct VisualProblem {
    pub fault: TemplateFault,
    pub line: Option<u32>,
}

#[derive(Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateFault {
    #[error("{opened} is not closed, add {missing} after line {after_line}")]
    Unclosed {
        opened: String,
        missing: String,
        template_line: u32,
        after_line: u32,
    },
    #[error("{message}")]
    Wrong {
        message: String,
        template_line: Option<u32>,
    },
    #[error("the page is larger than {most_bytes} bytes")]
    TooLarge { most_bytes: usize },
}

impl fmt::Debug for TemplateFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unclosed { .. } => "Unclosed",
            Self::Wrong { .. } => "Wrong",
            Self::TooLarge { .. } => "TooLarge",
        })
    }
}

impl Visual {
    pub fn with_hidden(self, hide: impl Fn(String) -> String) -> Self {
        match self {
            Self::Page(page) => Self::Page(VisualPage {
                html: hide(page.html),
                data: VisualPage::hidden_data(page.data, &hide),
                template: page.template,
            }),
            Self::Problem(problem) => Self::Problem(VisualProblem {
                fault: problem.fault.with_hidden(hide),
                line: problem.line,
            }),
            Self::Cleared => Self::Cleared,
        }
    }
}

impl TemplateFault {
    fn with_hidden(self, hide: impl Fn(String) -> String) -> Self {
        match self {
            Self::Unclosed {
                opened,
                missing,
                template_line,
                after_line,
            } => Self::Unclosed {
                opened: hide(opened),
                missing: hide(missing),
                template_line,
                after_line,
            },
            Self::Wrong {
                message,
                template_line,
            } => Self::Wrong {
                message: hide(message),
                template_line,
            },
            Self::TooLarge { most_bytes } => Self::TooLarge { most_bytes },
        }
    }
}

impl VisualPage {
    pub fn hidden_data(data: String, hide: impl Fn(String) -> String) -> String {
        let Ok(before) = serde_json::from_str::<Value>(&data) else {
            return nothing_to_show();
        };
        let whole = hide(data);
        if is_json(&whole) {
            return whole;
        }
        let whole = hide(each_hidden(before, &hide).to_string());
        if is_json(&whole) {
            whole
        } else {
            nothing_to_show()
        }
    }
}

fn nothing_to_show() -> String {
    Value::from(RedactedText::hidden().as_str()).to_string()
}

fn is_json(text: &str) -> bool {
    serde_json::from_str::<Value>(text).is_ok()
}

fn each_hidden(value: Value, hide: &impl Fn(String) -> String) -> Value {
    match value {
        Value::String(text) => Value::String(hide(text)),
        Value::Number(number) => {
            let written = number.to_string();
            let hidden = hide(written.clone());
            if hidden == written {
                Value::Number(number)
            } else {
                Value::String(hidden)
            }
        }
        Value::Array(items) => {
            let hidden = items.into_iter().map(|item| each_hidden(item, hide));
            Value::Array(hidden.collect())
        }
        Value::Object(members) => {
            let hidden = members.into_iter();
            let hidden = hidden.map(|(name, item)| (hide(name), each_hidden(item, hide)));
            Value::Object(hidden.collect::<Map<_, _>>())
        }
        other @ (Value::Null | Value::Bool(_)) => other,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PageScript {
    pub document: DocPath,
    pub moment: ScriptMoment,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PageHost(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a page cannot ask for this host")]
pub struct PageHostError;

impl PageHost {
    pub fn of(url: &str) -> Result<Self, PageHostError> {
        let address = Address::of(url).map_err(|_| PageHostError)?;
        let is_plain = |letter: char| {
            letter.is_ascii_alphanumeric() || matches!(letter, '.' | '-' | '_' | ':' | '[' | ']')
        };
        if !address.host.chars().all(is_plain) {
            return Err(PageHostError);
        }
        let (scheme, usual_port) = if address.is_tls {
            ("https", 443)
        } else {
            ("http", 80)
        };
        let port = if address.port == usual_port {
            String::new()
        } else {
            format!(":{}", address.port)
        };
        Ok(Self(format!("{scheme}://{}{port}", address.host)))
    }

    pub fn origin(&self) -> &str {
        &self.0
    }

    pub fn name(&self) -> &str {
        self.0.split_once("://").map_or(&self.0, |(_, name)| name)
    }
}

impl TryFrom<String> for PageHost {
    type Error = PageHostError;

    fn try_from(text: String) -> Result<Self, PageHostError> {
        Self::of(&text)
    }
}

impl From<PageHost> for String {
    fn from(host: PageHost) -> Self {
        host.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PageAnswer {
    pub script: PageScript,
    pub template: ContentHash,
    pub host: PageHost,
    pub is_allowed: bool,
}

impl PageAnswer {
    pub fn is_for(&self, script: &PageScript, host: &PageHost) -> bool {
        self.script == *script && self.host == *host
    }

    pub fn join(self, answers: &mut BTreeSet<Self>) -> bool {
        answers.retain(|kept| {
            kept.script != self.script || (kept.template == self.template && kept.host != self.host)
        });
        answers.insert(self)
    }
}
