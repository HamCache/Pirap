use gpui_kit::{Context, Window};
use pirap_application::session::{CookieFormError, CookieGroup, CookieList, DeletedCookies};
use pirap_domain::{Cookie, SecretValue, Timestamp};
use pirap_text::Moment;

use crate::screens::cookies::CookiePanel;
use crate::screens::cookies::editor::Trouble;
use crate::screens::cookies::model::{CookieModel, CookieView};
use crate::shell::Shell;

const VALUE: &str = "made-up-value";

struct Drawn {
    name: &'static str,
    path: &'static str,
    expires: &'static str,
    is_secure: bool,
    is_http_only: bool,
}

const LOCAL: [Drawn; 2] = [
    Drawn {
        name: "session_id",
        path: "/",
        expires: "",
        is_secure: false,
        is_http_only: true,
    },
    Drawn {
        name: "theme",
        path: "/",
        expires: "2027-01-31 18:00",
        is_secure: false,
        is_http_only: false,
    },
];

const AUTH: [Drawn; 2] = [
    Drawn {
        name: "refresh",
        path: "/token",
        expires: "2027-01-07 14:32",
        is_secure: true,
        is_http_only: true,
    },
    Drawn {
        name: "csrf",
        path: "/",
        expires: "",
        is_secure: true,
        is_http_only: false,
    },
];

fn group(domain: &str, drawn: &[Drawn], cx: &mut Context<CookiePanel>) -> CookieGroup {
    let cookies = drawn
        .iter()
        .map(|cookie| Cookie {
            name: cookie.name.to_owned(),
            value: SecretValue::new(VALUE),
            domain: domain.to_owned(),
            is_for_subdomains: false,
            path: cookie.path.to_owned(),
            expires: Moment::from_typed(cookie.expires, cx),
            is_secure: cookie.is_secure,
            is_http_only: cookie.is_http_only,
            same_site: None,
            created_at: Timestamp::from_millis(0),
            private_to_scripts_of: None,
        })
        .collect();
    CookieGroup {
        domain: domain.to_owned(),
        cookies,
    }
}

fn model(groups: Vec<CookieGroup>, deleted: Option<DeletedCookies>) -> CookieModel {
    CookieModel {
        workspace: "axum-shop".into(),
        view: CookieView::Ready(CookieList {
            count: groups.iter().map(|group| group.cookies.len()).sum(),
            groups,
            deleted,
        }),
    }
}

pub(crate) fn show(
    shell: &mut Shell,
    name: &str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> bool {
    shell.cookies.update(cx, |cookies, cx| {
        cookies.open(window, cx);
        let local = group("localhost", &LOCAL, cx);
        let auth = group("auth.example.com", &AUTH, cx);
        let shown = match name {
            "empty" => model(Vec::new(), None),
            "deleted" => {
                let deleted = DeletedCookies {
                    domain: Some(auth.domain.clone()),
                    count: AUTH.len(),
                };
                model(vec![local], Some(deleted))
            }
            _ => model(vec![local, auth.clone()], None),
        };
        cookies.set(shown, cx);
        match name {
            "add" | "error" => {
                cookies.add("", window, cx);
                let domain = if name == "add" {
                    "shop.example.com"
                } else {
                    "co.th"
                };
                cookies.fill("session_id", VALUE, domain, window, cx);
                if name == "error" {
                    let refusal = CookieFormError::SharedDomain(domain.to_owned());
                    cookies.trouble(Trouble::of(refusal), cx);
                }
            }
            "edit" => cookies.change(&auth.cookies[0], window, cx),
            _ => {}
        }
    });
    true
}

impl CookiePanel {
    fn fill(
        &mut self,
        name: &str,
        value: &str,
        domain: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        editor.is_secure = true;
        for (input, text) in [
            (&editor.name, name),
            (&editor.value, value),
            (&editor.domain, domain),
        ] {
            let text = text.to_owned();
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }
}
