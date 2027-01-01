use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Window, div, px};
use pirap_components::{Choice, Dropdown, KnownNames, words};
use pirap_domain::request::{HttpChoice, ProxyChoice, RequestSettings};
use pirap_text::Msg;
use pirap_themes::tokens;

use super::super::Shown;
use super::proxy::proxy_choice;
use super::rows::{Line, Note, toggle};
use super::tls::{certificate_rows, verify_row, versions_row};
use super::typed::TypedBox;
use super::{Settings, alter};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::Page;

const NUMBER_WIDTH: f32 = 90.;

fn numbered(
    one: &TypedBox,
    label: Msg,
    unit: Msg,
    names: &KnownNames,
    page: &Page,
    usual: String,
    cx: &App,
) -> Div {
    let field = one
        .field(label, names, cx)
        .hint(usual)
        .wrong(one.wrong(page, cx).is_some());
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().w(px(NUMBER_WIDTH)).child(field))
        .child(words(unit.text(cx)).text_color(tokens(cx).muted))
}

fn http_choice(settings: &RequestSettings, cx: &mut Context<RequestScreen>) -> AnyElement {
    let choice = |value, title: Msg, about: Msg| Choice::new(value, title.text(cx), about.text(cx));
    let only = |value, title: &'static str| Choice::new(value, title, Msg::ConfigOnlyThis.text(cx));
    let choices = vec![
        choice(
            HttpChoice::Automatic,
            Msg::ConfigAutomatic,
            Msg::ConfigAutomaticAbout,
        ),
        only(HttpChoice::Http1, "HTTP/1.1"),
        only(HttpChoice::Http2, "HTTP/2"),
    ];
    let screen = cx.entity();
    let dropdown = Dropdown::new(
        "config-http",
        Msg::ConfigHttp.text(cx),
        choices,
        Some(&settings.http),
        move |picked: &HttpChoice, _, cx| {
            let picked = *picked;
            screen.update(cx, |screen, cx| {
                alter(screen, cx, |settings| settings.http = picked);
            });
        },
    );
    div().w(px(180.)).child(dropdown).into_any_element()
}

pub(super) fn parsing(
    settings: &RequestSettings,
    cx: &mut Context<RequestScreen>,
) -> [AnyElement; 2] {
    let encode = toggle(
        "config-encode-url",
        Msg::ConfigEncodeUrl,
        settings.encode_url,
        |settings, is_on| settings.encode_url = is_on,
        cx,
    );
    let strict = toggle(
        "config-strict-http",
        Msg::ConfigStrict,
        settings.strict_http,
        |settings, is_on| settings.strict_http = is_on,
        cx,
    );
    [
        Line {
            id: "config-encode-url",
            name: Msg::ConfigEncodeUrl,
            note: Note::About(Msg::ConfigEncodeUrlAbout),
            restore: |settings| settings.encode_url = RequestSettings::default().encode_url,
        }
        .beside(encode, settings, cx),
        Line {
            id: "config-strict-http",
            name: Msg::ConfigStrict,
            note: Note::About(Msg::ConfigStrictAbout),
            restore: |settings| settings.strict_http = RequestSettings::default().strict_http,
        }
        .beside(strict, settings, cx),
    ]
}

impl Settings {
    pub(super) fn tls(
        &mut self,
        shown: &mut Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Vec<AnyElement> {
        let (page, names) = (shown.page, shown.names);
        let settings = &page.request.settings;
        let mut rows = vec![verify_row(settings, cx)];
        rows.extend(certificate_rows(shown, window, cx));
        rows.push(versions_row(settings, cx));
        let wrong = self.ciphers.wrong(page, cx);
        let field = self
            .ciphers
            .field(Msg::ConfigCiphers, names, cx)
            .wrong(wrong.is_some())
            .hint("TLS_AES_256_GCM_SHA384");
        let line = Line {
            id: "config-ciphers",
            name: Msg::ConfigCiphers,
            note: Note::unless_wrong(Msg::ConfigCiphersAbout, wrong),
            restore: |settings| settings.ciphers.clear(),
        };
        let control = div().flex_1().min_w_0().child(field);
        rows.push(line.above(control, settings, cx));
        rows
    }

    pub(super) fn connection(
        &mut self,
        shown: &mut Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Vec<AnyElement> {
        let (page, names) = (shown.page, shown.names);
        let settings = &page.request.settings;
        let http = http_choice(settings, cx);
        let timeout = numbered(
            &self.timeout,
            Msg::ConfigTimeout,
            Msg::ConfigMilliseconds,
            names,
            page,
            RequestSettings::default().timeout_ms.to_string(),
            cx,
        );
        let cookies = toggle(
            "config-cookies",
            Msg::ConfigCookies,
            settings.use_cookies,
            |settings, is_on| settings.use_cookies = is_on,
            cx,
        );
        let proxy = proxy_choice(settings, cx);
        let mut rows = vec![
            Line {
                id: "config-http",
                name: Msg::ConfigHttp,
                note: Note::About(Msg::ConfigHttpAbout),
                restore: |settings| settings.http = RequestSettings::default().http,
            }
            .beside(http, settings, cx),
            Line {
                id: "config-timeout",
                name: Msg::ConfigTimeoutName,
                note: Note::unless_wrong(Msg::ConfigTimeoutAbout, self.timeout.wrong(page, cx)),
                restore: |settings| settings.timeout_ms = RequestSettings::default().timeout_ms,
            }
            .beside(timeout, settings, cx),
            Line {
                id: "config-proxy",
                name: Msg::ConfigProxy,
                note: Note::About(Msg::ConfigProxyAbout),
                restore: |settings| settings.proxy = ProxyChoice::Inherit,
            }
            .beside(proxy, settings, cx),
        ];
        rows.extend(self.proxy.rows(shown, window, cx));
        rows.push(
            Line {
                id: "config-cookies",
                name: Msg::ConfigCookies,
                note: Note::About(Msg::ConfigCookiesAbout),
                restore: |settings| settings.use_cookies = RequestSettings::default().use_cookies,
            }
            .beside(cookies, settings, cx),
        );
        rows
    }

    pub(super) fn redirects(
        &mut self,
        page: &Page,
        names: &KnownNames,
        cx: &mut Context<RequestScreen>,
    ) -> Vec<AnyElement> {
        let settings = &page.request.settings;
        let follow = toggle(
            "config-follow-redirects",
            Msg::ConfigFollow,
            settings.follow_redirects,
            |settings, is_on| settings.follow_redirects = is_on,
            cx,
        );
        let most = numbered(
            &self.most_redirects,
            Msg::ConfigMostRedirects,
            Msg::ConfigTimes,
            names,
            page,
            RequestSettings::default().most_redirects.to_string(),
            cx,
        );
        let keep = toggle(
            "config-keep-method",
            Msg::ConfigKeepMethod,
            settings.keep_method,
            |settings, is_on| settings.keep_method = is_on,
            cx,
        );
        let auth = toggle(
            "config-send-auth",
            Msg::ConfigSendAuth,
            settings.send_auth_to_other_hosts,
            |settings, is_on| settings.send_auth_to_other_hosts = is_on,
            cx,
        );
        let referer = toggle(
            "config-drop-referer",
            Msg::ConfigDropReferer,
            settings.drop_referer,
            |settings, is_on| settings.drop_referer = is_on,
            cx,
        );
        let auth_note = if settings.send_auth_to_other_hosts {
            Note::Risk(Msg::ConfigSendAuthAbout)
        } else {
            Note::About(Msg::ConfigSendAuthAbout)
        };
        vec![
            Line {
                id: "config-follow-redirects",
                name: Msg::ConfigFollow,
                note: Note::About(Msg::ConfigFollowAbout),
                restore: |settings| {
                    settings.follow_redirects = RequestSettings::default().follow_redirects;
                },
            }
            .beside(follow, settings, cx),
            Line {
                id: "config-most-redirects",
                name: Msg::ConfigMostRedirects,
                note: Note::unless_wrong(
                    Msg::ConfigMostRedirectsAbout,
                    self.most_redirects.wrong(page, cx),
                ),
                restore: |settings| {
                    settings.most_redirects = RequestSettings::default().most_redirects;
                },
            }
            .beside(most, settings, cx),
            Line {
                id: "config-keep-method",
                name: Msg::ConfigKeepMethod,
                note: Note::About(Msg::ConfigKeepMethodAbout),
                restore: |settings| settings.keep_method = RequestSettings::default().keep_method,
            }
            .beside(keep, settings, cx),
            Line {
                id: "config-send-auth",
                name: Msg::ConfigSendAuth,
                note: auth_note,
                restore: |settings| {
                    settings.send_auth_to_other_hosts =
                        RequestSettings::default().send_auth_to_other_hosts;
                },
            }
            .beside(auth, settings, cx),
            Line {
                id: "config-drop-referer",
                name: Msg::ConfigDropReferer,
                note: Note::About(Msg::ConfigDropRefererAbout),
                restore: |settings| settings.drop_referer = RequestSettings::default().drop_referer,
            }
            .beside(referer, settings, cx),
        ]
    }
}
