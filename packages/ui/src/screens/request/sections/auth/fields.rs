use gpui_kit::{Context, SharedString};
use pirap_domain::AuthData;
use pirap_domain::request::Request;
use pirap_text::Msg;

use crate::screens::request::RequestScreen;
use crate::screens::request::model::RequestChange;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Typed {
    Text,
    Seconds,
    Bytes,
}

impl Typed {
    pub fn filled_and_hinted(self, usual: &'static str) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Text => (usual, None),
            Self::Seconds | Self::Bytes => ("", (!usual.is_empty()).then_some(usual)),
        }
    }

    pub fn allows(self, text: &str) -> bool {
        if text.contains("{{") {
            return true;
        }
        match self {
            Self::Text => true,
            Self::Seconds => text.trim().parse::<i64>().is_ok(),
            Self::Bytes => text.trim().parse::<usize>().is_ok(),
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Choosing {
    pub value: &'static str,
    pub title: SharedString,
    pub about: Msg,
}

#[derive(Debug, Clone)]
pub(super) enum Field {
    Line {
        key: &'static str,
        label: SharedString,
        usual: &'static str,
        typed: Typed,
    },
    Block {
        key: &'static str,
        label: SharedString,
        usual: &'static str,
    },
    Secret {
        key: &'static str,
        label: SharedString,
    },
    Switch {
        key: &'static str,
        label: Msg,
        usual: bool,
    },
    Pick {
        key: &'static str,
        label: SharedString,
        usual: &'static str,
        choices: Vec<Choosing>,
    },
    Either {
        key: &'static str,
        label: SharedString,
        off: Choosing,
        on: Choosing,
    },
    Lines {
        key: &'static str,
        label: SharedString,
        about: Msg,
    },
}

pub(super) fn line(key: &'static str, label: impl Into<SharedString>) -> Field {
    line_of(key, label, "", Typed::Text)
}

pub(super) fn line_of(
    key: &'static str,
    label: impl Into<SharedString>,
    usual: &'static str,
    typed: Typed,
) -> Field {
    Field::Line {
        key,
        label: label.into(),
        usual,
        typed,
    }
}

pub(super) fn block(key: &'static str, label: impl Into<SharedString>) -> Field {
    Field::Block {
        key,
        label: label.into(),
        usual: "{}",
    }
}

pub(super) fn secret(key: &'static str, label: impl Into<SharedString>) -> Field {
    Field::Secret {
        key,
        label: label.into(),
    }
}

pub(super) fn switch(key: &'static str, label: Msg, usual: bool) -> Field {
    Field::Switch { key, label, usual }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Entry {
    Left,
    Text(String),
    On(bool),
}

impl Entry {
    pub fn unless_usual(text: &str, usual: &str) -> Self {
        if text == usual {
            Self::Left
        } else {
            Self::Text(text.to_owned())
        }
    }
}

pub(super) fn text_of(request: &Request, key: &str, usual: &str) -> String {
    let written = request.auth.as_ref().and_then(|data| data.text(key));
    written.unwrap_or_else(|| usual.to_owned())
}

pub(super) fn block_of<'a>(request: &'a Request, key: &str, usual: &'static str) -> &'a str {
    let written = request.auth.as_ref().and_then(|data| data.0.get(key));
    written.and_then(|value| value.as_str()).unwrap_or(usual)
}

fn put(data: &mut AuthData, key: &str, entry: Entry) {
    match entry {
        Entry::Left => {
            data.0.shift_remove(key);
        }
        Entry::Text(text) => {
            data.0.insert(key.to_owned(), text.into());
        }
        Entry::On(is_on) => {
            data.0.insert(key.to_owned(), is_on.into());
        }
    }
}

pub(super) fn with_entry(request: &Request, key: &str, entry: Entry) -> RequestChange {
    let mut auth = request.auth.clone();
    if let Some(data) = &mut auth {
        put(data, key, entry);
    }
    RequestChange::Auth(auth)
}

pub(super) fn write(
    screen: &mut RequestScreen,
    key: &str,
    entry: Entry,
    cx: &mut Context<RequestScreen>,
) {
    let page = screen.model.page.as_ref();
    if let Some(change) = page.map(|page| with_entry(&page.request, key, entry)) {
        screen.change(change, cx);
    }
}
