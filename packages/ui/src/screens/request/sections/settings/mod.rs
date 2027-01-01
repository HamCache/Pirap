mod keys;
mod proxy;
mod rows;
mod tls;
mod typed;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use pirap_components::{Button, Choice, Dropdown, KnownNames, Mark, words};
use pirap_domain::request::{
    ClientCertificate, HttpChoice, ProxyChoice, ProxyServer, RequestSettings,
};
use pirap_text::Msg;
use pirap_themes::tokens;

use self::keys::Followed;
use self::proxy::{ProxyFields, proxy_choice};
use self::rows::{Line, Note, toggle};
use self::tls::{certificate_rows, ciphers_box, verify_row, versions_row};
use self::typed::TypedBox;
use super::{Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::head;
use crate::screens::request::model::{Page, RequestChange};

const NUMBER_WIDTH: f32 = 90.;

pub(super) struct Settings {
    timeout: TypedBox,
    most_redirects: TypedBox,
    proxy: ProxyFields,
    left_behind_proxy: Option<ProxyServer>,
    ciphers: TypedBox,
    left_behind_certificates: Vec<ClientCertificate>,
    followed: Followed,
}

fn alter(
    screen: &mut RequestScreen,
    cx: &mut Context<RequestScreen>,
    change: impl FnOnce(&mut RequestSettings),
) {
    let page = screen.model.page.as_ref();
    let Some(current) = page.map(|page| &page.request.settings) else {
        return;
    };
    let mut next = current.clone();
    change(&mut next);
    if next != *current {
        screen.change(RequestChange::Settings(Box::new(next)), cx);
    }
}

fn whole_milliseconds(typed: &str, settings: &mut RequestSettings) -> Result<(), Msg> {
    let read = typed.trim().parse();
    settings.timeout_ms = read.map_err(|_| Msg::ConfigWrongTimeout)?;
    Ok(())
}

fn whole_count(typed: &str, settings: &mut RequestSettings) -> Result<(), Msg> {
    let read = typed.trim().parse();
    settings.most_redirects = read.map_err(|_| Msg::ConfigWrongCount)?;
    Ok(())
}

impl Tab for Settings {
    fn mark(page: &Page) -> Mark {
        dot_when(!page.request.settings.is_default())
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            timeout: TypedBox::new(
                "config-timeout",
                |settings| settings.timeout_ms.to_string(),
                whole_milliseconds,
                page,
                window,
                cx,
            ),
            most_redirects: TypedBox::new(
                "config-most-redirects",
                |settings| settings.most_redirects.to_string(),
                whole_count,
                page,
                window,
                cx,
            ),
            proxy: ProxyFields::new(page, window, cx),
            left_behind_proxy: None,
            ciphers: ciphers_box(page, window, cx),
            left_behind_certificates: Vec::new(),
            followed: Followed::default(),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        for one in self.boxes() {
            one.follow(page, window, cx);
        }
    }

    fn draw(
        &mut self,
        mut shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let page = shown.page;
        let mut rows = vec![connection_head(page, cx)];
        rows.extend(self.connection(&mut shown, window, cx));
        rows.push(section(Msg::ConfigRedirects, cx));
        rows.extend(self.redirects(page, shown.names, cx));
        rows.push(section(Msg::ConfigParsing, cx));
        rows.extend(parsing(&page.request.settings, cx));
        rows.push(section(Msg::ConfigTls, cx));
        rows.extend(self.tls(&mut shown, window, cx));
        self.followed.around(rows, window, cx).into_any_element()
    }
}

fn section(title: Msg, cx: &mut Context<RequestScreen>) -> AnyElement {
    head(title.text(cx), []).into_any_element()
}

fn connection_head(page: &Page, cx: &mut Context<RequestScreen>) -> AnyElement {
    let reset = Button::new("reset-settings", Msg::ConfigReset.text(cx))
        .disabled(is_untouched(&page.request.settings))
        .on_click(cx.listener(|screen, _, window, cx| screen.reset_settings(window, cx)));
    head(Msg::ConfigConnection.text(cx), [reset.into_any_element()]).into_any_element()
}

fn is_untouched(settings: &RequestSettings) -> bool {
    let first = RequestSettings {
        run_scripts: settings.run_scripts,
        extra: settings.extra.clone(),
        ..RequestSettings::default()
    };
    *settings == first
}

fn numbered(
    one: &TypedBox,
    label: Msg,
    unit: Msg,
    names: &KnownNames,
    page: &Page,
    cx: &gpui_kit::App,
) -> gpui_kit::Div {
    let field = one
        .field(label, names, cx)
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

fn parsing(settings: &RequestSettings, cx: &mut Context<RequestScreen>) -> [AnyElement; 2] {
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
    fn boxes(&mut self) -> impl Iterator<Item = &mut TypedBox> {
        let own = [
            &mut self.timeout,
            &mut self.most_redirects,
            &mut self.ciphers,
        ];
        own.into_iter().chain(self.proxy.boxes())
    }

    fn tls(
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

    fn connection(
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
                restore: |settings| settings.proxy = ProxyChoice::System,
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

    fn redirects(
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

impl RequestScreen {
    fn settings_tab(&mut self) -> Option<&mut Settings> {
        self.editor.as_mut()?.sections.settings.as_mut()
    }

    fn reset_setting(
        &mut self,
        id: &str,
        restore: rows::Restore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.settings_tab() {
            for one in tab.boxes().into_iter().filter(|one| one.id == id) {
                one.revert();
            }
        }
        self.close_secrets(window, cx);
        alter(self, cx, restore);
        self.follow_settings(window, cx);
    }

    fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.settings_tab() {
            for one in tab.boxes() {
                one.revert();
            }
        }
        self.close_secrets(window, cx);
        alter(self, cx, |settings| {
            *settings = RequestSettings {
                run_scripts: settings.run_scripts,
                extra: std::mem::take(&mut settings.extra),
                ..RequestSettings::default()
            };
        });
        self.follow_settings(window, cx);
    }

    fn close_secrets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.model.page.clone();
        if let (Some(editor), Some(page)) = (&mut self.editor, page) {
            editor.secrets.close_all(&page, window, cx);
        }
    }

    fn follow_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.model.page.clone() else {
            return;
        };
        if let Some(tab) = self.settings_tab() {
            tab.follow(&page, window, cx);
        }
        cx.notify();
    }
}
