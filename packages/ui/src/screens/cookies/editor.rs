use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Subscription, Window};
use pirap_application::session::{CookieForm, CookieFormError, CookiePlace};
use pirap_domain::{Cookie, CookieRefusal, SecretValue, Timestamp};
use pirap_text::{Moment, Msg};

use super::CookiePanel;
use super::model::FormId;

const LIKE_A_TIME: &str = "2027-01-31 18:00";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Name,
    Domain,
    Path,
    Expires,
    Form,
}

pub(super) struct Trouble {
    pub(super) part: Part,
    pub(super) message: Msg,
}

pub(super) struct Editor {
    pub(super) id: FormId,
    pub(super) before: Option<CookiePlace>,
    pub(super) saving: Option<CookieForm>,
    pub(super) name: Entity<InputState>,
    pub(super) value: Entity<InputState>,
    pub(super) domain: Entity<InputState>,
    pub(super) path: Entity<InputState>,
    pub(super) expires: Entity<InputState>,
    pub(super) is_secure: bool,
    pub(super) is_for_subdomains: bool,
    pub(super) is_value_shown: bool,
    pub(super) trouble: Option<Trouble>,
    kept_expiry: Option<Timestamp>,
    _typing: [Subscription; 5],
}

pub(super) enum Start<'a> {
    New { domain: &'a str },
    Change(&'a Cookie),
}

impl Editor {
    pub(super) fn open(
        id: FormId,
        start: Start<'_>,
        window: &mut Window,
        cx: &mut Context<CookiePanel>,
    ) -> Self {
        let cookie = match start {
            Start::Change(cookie) => Some(cookie),
            Start::New { .. } => None,
        };
        let domain = match start {
            Start::Change(cookie) => cookie.domain.clone(),
            Start::New { domain } => domain.to_owned(),
        };
        let expires = cookie.and_then(|cookie| cookie.expires);
        let expiry = expires.map_or_else(Default::default, |at| Moment::new(at, cx).typed());
        let texts = [
            cookie.map_or_else(String::new, |cookie| cookie.name.clone()),
            cookie.map_or_else(String::new, |cookie| cookie.value.expose().to_owned()),
            domain,
            cookie.map_or_else(|| "/".to_owned(), |cookie| cookie.path.clone()),
            expiry.to_string(),
        ];
        let [name, value, domain, path, expires_field] = texts.map(|text| {
            cx.new(|cx| {
                let mut input = InputState::new(window, cx);
                input.set_value(text, window, cx);
                input
            })
        });
        value.update(cx, |value, cx| value.set_masked(true, window, cx));
        expires_field.update(cx, |field, cx| {
            field.set_placeholder(LIKE_A_TIME, window, cx);
        });
        let typing = [&name, &value, &domain, &path, &expires_field].map(|input| {
            cx.subscribe_in(
                input,
                window,
                |panel, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => panel.typed(cx),
                    InputEvent::PressEnter { .. } => panel.save(cx),
                    _ => {}
                },
            )
        });
        name.update(cx, |name, cx| name.focus(window, cx));
        Self {
            id,
            before: cookie.map(CookiePlace::of),
            saving: None,
            name,
            value,
            domain,
            path,
            expires: expires_field,
            is_secure: cookie.is_some_and(|cookie| cookie.is_secure),
            is_for_subdomains: cookie.is_some_and(|cookie| cookie.is_for_subdomains),
            is_value_shown: false,
            trouble: None,
            kept_expiry: expires,
            _typing: typing,
        }
    }

    pub(super) fn form(&self, cx: &mut Context<CookiePanel>) -> Result<CookieForm, Trouble> {
        let text = |input: &Entity<InputState>, cx: &Context<CookiePanel>| {
            input.read(cx).value().to_string()
        };
        let typed = text(&self.expires, cx);
        let kept = self
            .kept_expiry
            .filter(|at| Moment::new(*at, cx).typed().as_ref() == typed.trim());
        let expires = match (typed.trim(), kept) {
            ("", _) => None,
            (_, Some(at)) => Some(at),
            (typed, None) => Some(Moment::from_typed(typed, cx).ok_or(Trouble {
                part: Part::Expires,
                message: Msg::CookiesExpiryWrong,
            })?),
        };
        Ok(CookieForm {
            name: text(&self.name, cx),
            value: SecretValue::new(text(&self.value, cx)),
            domain: text(&self.domain, cx),
            path: text(&self.path, cx),
            expires,
            is_secure: self.is_secure,
            is_for_subdomains: self.is_for_subdomains,
        })
    }
}

impl Trouble {
    pub(super) fn of(refusal: CookieFormError) -> Self {
        let (part, message) = match refusal {
            CookieFormError::NotADomain => (Part::Domain, Msg::CookiesNotADomain),
            CookieFormError::SharedDomain(domain) => {
                (Part::Domain, Msg::CookiesSharedDomain { domain })
            }
            CookieFormError::Path => (Part::Path, Msg::CookiesPathWrong),
            CookieFormError::AlreadyOver => (Part::Expires, Msg::CookiesExpiryOver),
            CookieFormError::NameTaken(domain) => (Part::Name, Msg::CookiesNameTaken { domain }),
            CookieFormError::Gone => (Part::Form, Msg::CookiesGone),
            CookieFormError::Refused(refusal) => (Part::Name, refusal_message(&refusal)),
            CookieFormError::Session(error) => (
                Part::Form,
                Msg::CookiesNotSaved {
                    why: error.to_string(),
                },
            ),
        };
        Self { part, message }
    }
}

fn refusal_message(refusal: &CookieRefusal) -> Msg {
    match refusal {
        CookieRefusal::Empty => Msg::CookiesNoName,
        CookieRefusal::TooLong => Msg::CookiesTooLong,
        CookieRefusal::BrokenPromise => Msg::CookiesBrokenPromise,
        CookieRefusal::Character
        | CookieRefusal::OtherDomain
        | CookieRefusal::SharedDomain
        | CookieRefusal::NeedsTls
        | CookieRefusal::CoversASecureOne => Msg::CookiesBadCharacter,
    }
}
