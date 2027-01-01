use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use pirap_domain::json_text::without_comments;
use pirap_domain::request::{
    Body, ClientCertificate, FormValue, GraphQl, ProxyChoice, RawLanguage, Request, RequestSettings,
};
use pirap_domain::url_text::{
    self, UrlPart, cut_by_the_fragment, parts_of, path_value, with_params, with_scheme,
};
use pirap_domain::{
    Address, Carried, Delivery, Destination, DocPath, Document, HeaderEntry, SecretSlot,
    SecretValue, Through, Timestamp, spellings_in_the_host,
};
use serde_json::Value;

use super::certificate_rows::{FilesHere, certificate_by_host};
use super::credentials::{self, Login};
use super::fill::{Around, Filled, Filling, ValuesOfScripts};
use super::{FileUse, LoginProblem, Missing, OnScreen, SendProblem};
use crate::ports::{
    Certificate, Credentials, Part, PartContent, Payload, Proxy, SendOrder, SendSettings,
    StopSwitch,
};
use crate::secret_finder::SecretFinder;

pub(crate) struct Prepared {
    pub order: SendOrder,
    pub login: Option<Box<Login>>,
    pub environment: Option<DocPath>,
    pub deliveries: BTreeSet<Delivery>,
    pub to_the_proxy: BTreeSet<Delivery>,
    pub secrets: Vec<SecretValue>,
    pub uses_cookies: bool,
}

pub(crate) struct PreparedLogin {
    pub login: Box<Login>,
    pub settings: SendSettings,
    pub environment: Option<DocPath>,
    pub to_the_proxy: BTreeSet<Delivery>,
}

struct Files<'a> {
    here: Option<&'a dyn FilesHere>,
    document: &'a DocPath,
    problem: Option<SendProblem>,
}

impl Files<'_> {
    fn real(&mut self, purpose: FileUse, file: &str) -> PathBuf {
        match self.here.map(|here| here.chosen(purpose, file)) {
            None => PathBuf::new(),
            Some(Ok(real)) => real,
            Some(Err(problem)) => {
                self.problem.get_or_insert(problem);
                PathBuf::new()
            }
        }
    }

    fn body(&mut self, file: &str, into: &mut Filled) -> PathBuf {
        let real = self.real(FileUse::Body, file);
        into.carried.insert(Carried::Attached {
            document: self.document.clone(),
            file: real.to_string_lossy().into_owned(),
            written: file.to_owned(),
            is_elsewhere: false,
        });
        real
    }
}

pub(crate) fn prepare(
    on_screen: &OnScreen,
    finder: &SecretFinder,
    here: &dyn FilesHere,
    around: Around<'_>,
) -> Result<Prepared, SendProblem> {
    let Document::Request(request) = &on_screen.document else {
        return Err(SendProblem::NotARequest(on_screen.own.path.clone()));
    };
    let mut filling = Filling::new(on_screen, around);
    let mut filled = Filled::default();
    let mut of_the_payload = Filled::default();
    let mut of_the_proxy = Filled::default();
    let mut files = Files {
        here: Some(here),
        document: &on_screen.own.path,
        problem: None,
    };
    let url = url_of(request, &mut filling, &mut filled);
    let (headers, private_headers) = headers(on_screen, request, finder, &mut filling, &mut filled);
    let payload = payload(request, &mut filling, &mut of_the_payload, &mut files);
    let environment = on_screen.environment.as_ref().map(|level| &level.path);
    let auth = match on_screen.auth() {
        Some((holder, data)) => {
            credentials::read(holder, data, environment, &mut filling, &mut filled)
        }
        None => Ok((Credentials::None, None)),
    };
    let mut settings = settings(
        on_screen,
        &request.settings,
        &mut filling,
        &mut of_the_proxy,
        &mut files,
    );
    let by_host = match settings.client_certificate {
        Some(_) => None,
        None => certificate_by_host(on_screen, &url, here, &mut filling, &mut of_the_proxy),
    };
    filling.note_what_this_run_reached(&mut of_the_proxy);
    filling.finish()?;
    let (credentials, login) = auth?;
    let payload = payload?;
    let address = Address::of(&url)?;
    if let Some(problem) = files.problem {
        return Err(problem);
    }
    if let Some(found) = by_host.transpose()? {
        settings.client_certificate = Some(found.certificate);
        filled.carried.insert(found.carried);
    }
    let is_payload_private =
        !(of_the_payload.secrets.is_empty() && of_the_payload.carried.is_empty());
    filled.carried.add(of_the_payload.carried);
    filled.secrets.append(&mut of_the_payload.secrets);
    if let Some(login) = &login {
        filled.carried.add(login.carried_with_a_token());
    }
    filled
        .carried
        .extend(certificates(on_screen, request, &settings));
    let mut deliveries = deliveries_to(
        &address,
        &settings,
        filled.carried.to(&address),
        environment,
    );
    let to_the_proxy = deliveries_to_the_proxy(
        of_the_proxy.carried.into_what_anyone_gets(),
        &settings,
        environment,
    )?;
    deliveries.extend(to_the_proxy.iter().cloned());
    let mut secrets = filled.secrets;
    secrets.extend(of_the_proxy.secrets);
    if let Some(login) = &login {
        secrets.extend(login.known.secrets.iter().cloned());
    }
    secrets.extend(spellings_in_the_host(&url, &secrets));
    secrets.extend(spellings_in_the_proxy(&settings, &secrets));
    Ok(Prepared {
        order: SendOrder {
            method: request.method.trim().to_owned(),
            url,
            headers,
            private_headers,
            added_headers_off: request.added_headers_off.clone(),
            credentials,
            payload,
            is_payload_private,
            settings,
            cookies: None,
        },
        login,
        environment: environment.cloned(),
        deliveries,
        to_the_proxy,
        secrets,
        uses_cookies: request.settings.use_cookies,
    })
}

pub(crate) fn prepare_login(
    on_screen: &OnScreen,
    around: Around<'_>,
) -> Result<PreparedLogin, SendProblem> {
    let mut filling = Filling::new(on_screen, around);
    let environment = on_screen.environment.as_ref().map(|level| &level.path);
    let (holder, data) = on_screen.auth().ok_or(LoginProblem::NoLogin)?;
    let (mut ignored, mut of_the_proxy) = (Filled::default(), Filled::default());
    let auth = credentials::read(holder, data, environment, &mut filling, &mut ignored);
    let usual = RequestSettings::default();
    let written = match &on_screen.document {
        Document::Request(request) => &request.settings,
        _ => &usual,
    };
    let mut files = Files {
        here: None,
        document: &on_screen.own.path,
        problem: None,
    };
    let settings = settings(
        on_screen,
        written,
        &mut filling,
        &mut of_the_proxy,
        &mut files,
    );
    filling.note_what_this_run_reached(&mut of_the_proxy);
    filling.finish()?;
    let (_, Some(mut login)) = auth? else {
        return Err(LoginProblem::NoLogin.into());
    };
    let to_the_proxy = deliveries_to_the_proxy(
        of_the_proxy.carried.into_what_anyone_gets(),
        &settings,
        environment,
    )?;
    login.known.secrets.extend(of_the_proxy.secrets);
    let of_the_proxy = spellings_in_the_proxy(&settings, &login.known.secrets);
    login.known.secrets.extend(of_the_proxy);
    Ok(PreparedLogin {
        login,
        settings,
        environment: environment.cloned(),
        to_the_proxy,
    })
}

fn spellings_in_the_proxy(settings: &SendSettings, secrets: &[SecretValue]) -> Vec<SecretValue> {
    match &settings.proxy {
        Proxy::Custom { url, .. } => spellings_in_the_host(url, secrets),
        _ => Vec::new(),
    }
}

fn deliver(
    carried: BTreeSet<Carried>,
    to: &Destination,
    environment: Option<&DocPath>,
) -> BTreeSet<Delivery> {
    let deliveries = carried.into_iter().map(|what| Delivery {
        environment: environment.cloned(),
        what,
        to: to.clone(),
    });
    deliveries.collect()
}

pub(crate) fn deliveries_to(
    address: &Address,
    settings: &SendSettings,
    carried: BTreeSet<Carried>,
    environment: Option<&DocPath>,
) -> BTreeSet<Delivery> {
    let to = Destination::new(address, settings.verify_tls, through(&settings.proxy))
        .that_sends_auth_on(sends_auth_on(settings));
    deliver(carried, &to, environment)
}

pub(crate) fn deliveries_to_the_browser(
    address: &Address,
    carried: BTreeSet<Carried>,
    environment: Option<&DocPath>,
) -> BTreeSet<Delivery> {
    let to = Destination::new(address, true, Through::TheProxyOfThisComputer);
    deliver(carried, &to, environment)
}

fn deliveries_to_the_proxy(
    carried: BTreeSet<Carried>,
    settings: &SendSettings,
    environment: Option<&DocPath>,
) -> Result<BTreeSet<Delivery>, SendProblem> {
    let Proxy::Custom { url, .. } = &settings.proxy else {
        return Ok(BTreeSet::new());
    };
    let to = Destination::of_the_proxy(url, settings.verify_tls);
    let to = to.map_err(|_| SendProblem::BadProxy)?;
    Ok(deliver(carried, &to, environment))
}

fn rows(
    rows: &[HeaderEntry],
    filling: &mut Filling<'_>,
    into: &mut Filled,
) -> Vec<(String, String)> {
    let used = rows
        .iter()
        .filter(|row| row.enabled && !row.name.trim().is_empty());
    used.map(|row| {
        let name = filling.fill(row.name.trim(), into);
        (name, filling.fill(&row.value, into))
    })
    .collect()
}

fn headers(
    on_screen: &OnScreen,
    request: &Request,
    finder: &SecretFinder,
    filling: &mut Filling<'_>,
    into: &mut Filled,
) -> (Vec<(String, String)>, Vec<String>) {
    let mut headers = Headers::default();
    for row in &request.headers {
        headers.add(row, finder, filling, into);
    }
    let of_the_request = names_of(&request.headers).chain(names_sent(&headers.sent));
    let switched_off = request.added_headers_off.iter().map(|name| lower(name));
    let mut decided: BTreeSet<String> = of_the_request.chain(switched_off).collect();
    for level in &on_screen.groups {
        let rows = &level.group.headers;
        let mut here = Headers::default();
        for row in last_of_each_name(rows) {
            if !decided.contains(&lower(&row.name)) {
                here.add(row, finder, filling, into);
            }
        }
        here.sent
            .retain(|(name, _)| !decided.contains(&lower(name)));
        decided.extend(names_of(rows).chain(names_sent(&here.sent)));
        headers.sent.append(&mut here.sent);
        headers.private.append(&mut here.private);
    }
    (headers.sent, headers.private)
}

#[derive(Default)]
struct Headers {
    sent: Vec<(String, String)>,
    private: Vec<String>,
}

impl Headers {
    fn add(
        &mut self,
        row: &HeaderEntry,
        finder: &SecretFinder,
        filling: &mut Filling<'_>,
        into: &mut Filled,
    ) {
        let mut filled = Filled::default();
        for (name, value) in rows(std::slice::from_ref(row), filling, &mut filled) {
            let is_private = !filled.secrets.is_empty()
                || !filled.carried.is_empty()
                || finder.looks_secret(Some(&name), &value);
            if is_private && !self.private.contains(&name) {
                self.private.push(name.clone());
            }
            self.sent.push((name, value));
        }
        into.carried.add(filled.carried);
        into.secrets.append(&mut filled.secrets);
    }
}

pub(crate) fn lower(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

pub(crate) fn names_of(rows: &[HeaderEntry]) -> impl Iterator<Item = String> {
    let names = rows.iter().map(|row| lower(&row.name));
    names.filter(|name| !name.is_empty())
}

fn names_sent(headers: &[(String, String)]) -> impl Iterator<Item = String> {
    headers.iter().map(|(name, _)| lower(name))
}

pub(crate) fn last_of_each_name(rows: &[HeaderEntry]) -> Vec<&HeaderEntry> {
    let mut seen = BTreeSet::new();
    let used = rows.iter().rev().filter(|row| row.enabled);
    let mut last: Vec<&HeaderEntry> = used.filter(|row| seen.insert(lower(&row.name))).collect();
    last.reverse();
    last
}

struct NobodyIsAsked;

impl ValuesOfScripts for NobodyIsAsked {
    fn may_hide_a_secret(&self, _: &DocPath, _: &DocPath) -> bool {
        true
    }

    fn reached_something_private(&self) -> bool {
        true
    }
}

struct WhereItGoes {
    address: Address,
    is_private: bool,
}

fn where_it_goes(on_screen: &OnScreen) -> Option<WhereItGoes> {
    let Document::Request(request) = &on_screen.document else {
        return None;
    };
    let around = Around {
        scripts: &NobodyIsAsked,
        stop: &StopSwitch::default(),
        now: Timestamp::from_millis(0),
        random: None,
    };
    let mut filled = Filled::default();
    let url = url_of(request, &mut Filling::new(on_screen, around), &mut filled);
    Some(WhereItGoes {
        address: Address::of(&url).ok()?,
        is_private: !filled.secrets.is_empty(),
    })
}

pub(crate) fn host_of(on_screen: &OnScreen) -> Option<String> {
    let found = where_it_goes(on_screen).filter(|found| !found.is_private)?;
    Some(format!("{}:{}", found.address.host, found.address.port))
}

fn url_of(request: &Request, filling: &mut Filling<'_>, into: &mut Filled) -> String {
    let encodes = request.settings.encode_url;
    let mut url = String::new();
    for part in parts_of(&request.url) {
        let name = match part {
            UrlPart::Text(text) => {
                url += &filling.fill(text, into);
                continue;
            }
            UrlPart::PathVariable(name) => name,
        };
        let mut rows = request.path_variables.iter().rev();
        match rows.find(|row| row.name.trim() == name) {
            Some(row) if row.enabled => {
                let before = filling.missing.len();
                let value = filling.fill(&row.value, into);
                if value.is_empty() && filling.missing.len() == before {
                    let name = name.to_owned();
                    filling.missing.insert(Missing::PathVariable(name));
                }
                url += &path_value(&value, encodes);
            }
            Some(_) => url += &format!(":{name}"),
            None => {
                let name = name.to_owned();
                filling.missing.insert(Missing::PathVariable(name));
            }
        }
    }
    let params = rows(&request.params, filling, into);
    let url = with_scheme(&url);
    let cut = into.secrets.iter();
    let cut = cut.filter_map(|secret| cut_by_the_fragment(&url, secret.expose()));
    let pieces: Vec<SecretValue> = cut
        .flat_map(|(before, after)| [before, after])
        .map(SecretValue::new)
        .collect();
    into.secrets.extend(pieces);
    with_params(&url, &params, encodes)
}

fn payload(
    request: &Request,
    filling: &mut Filling<'_>,
    into: &mut Filled,
    files: &mut Files<'_>,
) -> Result<Payload, SendProblem> {
    let bytes = |content_type: &str, text: String| Payload::Bytes {
        content_type: Some(content_type.to_owned()),
        bytes: text.into_bytes(),
    };
    Ok(match &request.body {
        Body::None { .. } => Payload::Empty,
        Body::Raw { language, text, .. } => {
            let clean = match language {
                RawLanguage::Json => without_comments(text),
                RawLanguage::Text
                | RawLanguage::Javascript
                | RawLanguage::Html
                | RawLanguage::Xml => text.clone(),
            };
            if text.is_empty() {
                Payload::Empty
            } else {
                bytes(language.content_type(), filling.fill(&clean, into))
            }
        }
        Body::GraphQl(graphql) => {
            let text = graphql_text(graphql, filling, into)?;
            bytes(RawLanguage::Json.content_type(), text)
        }
        Body::Urlencoded { rows: fields, .. } => Payload::Form(rows(fields, filling, into)),
        Body::Binary { file, .. } if file.is_empty() => Payload::Empty,
        Body::Binary { file, .. } => Payload::Attached(files.body(file, into)),
        Body::FormData { rows, .. } => {
            let used = rows.iter().filter(|row| row.is_sent());
            let parts = used.map(|row| {
                let content_type = filling.fill(row.content_type.trim(), into);
                Part {
                    name: filling.fill(row.name.trim(), into),
                    content_type: (!content_type.is_empty()).then_some(content_type),
                    content: match &row.value {
                        FormValue::Value(text) => PartContent::Text(filling.fill(text, into)),
                        FormValue::Attached(file) => PartContent::Attached(files.body(file, into)),
                    },
                }
            });
            Payload::Multipart(parts.collect())
        }
    })
}

fn graphql_text(
    graphql: &GraphQl,
    filling: &mut Filling<'_>,
    into: &mut Filled,
) -> Result<String, SendProblem> {
    let quoted = |text: String| Value::String(text).to_string();
    let before = filling.missing.len();
    let query = quoted(filling.fill(&graphql.query, into));
    let variables = filling.fill(&without_comments(&graphql.variables), into);
    let variables = match variables.trim() {
        "" => "{}",
        written => written,
    };
    let is_known = filling.missing.len() == before;
    let is_an_object = serde_json::from_str::<Value>(variables).is_ok_and(|read| read.is_object());
    if is_known && !is_an_object {
        return Err(SendProblem::BadGraphQlVariables);
    }
    let operation = filling.fill(graphql.operation.trim(), into);
    let operation = if operation.is_empty() {
        String::new()
    } else {
        format!(",\"operationName\":{}", quoted(operation))
    };
    Ok(format!(
        "{{\"query\":{query},\"variables\":{variables}{operation}}}"
    ))
}

fn settings(
    on_screen: &OnScreen,
    written: &RequestSettings,
    filling: &mut Filling<'_>,
    of_the_proxy: &mut Filled,
    files: &mut Files<'_>,
) -> SendSettings {
    let (holder, proxy) = on_screen.proxy(&written.proxy);
    let proxy = match proxy {
        ProxyChoice::Inherit | ProxyChoice::System => Proxy::System,
        ProxyChoice::Off => Proxy::Off,
        ProxyChoice::Custom(server) => Proxy::Custom {
            url: with_scheme(&filling.fill(&server.url, of_the_proxy)),
            username: filling.fill(&server.username, of_the_proxy),
            password: SecretValue::new(filling.secret_field(
                holder,
                &SecretSlot::proxy_password(),
                Some(&server.password),
                of_the_proxy,
            )),
            bypass: (server.bypass.iter())
                .map(|host| filling.fill(host, of_the_proxy))
                .collect(),
        },
    };
    let mut kept_here = Filled::default();
    let slot = written.client_certificate.as_ref();
    let slot = slot.map(ClientCertificate::passphrase_slot);
    let mut passphrase = |filling: &mut Filling<'_>, text: &str| {
        let slot = slot
            .clone()
            .unwrap_or_else(SecretSlot::certificate_passphrase);
        let own = &on_screen.own;
        SecretValue::new(filling.secret_field(own, &slot, Some(text), &mut kept_here))
    };
    let client_certificate = written.client_certificate.as_ref().map(|one| match one {
        ClientCertificate::Pem {
            certificate,
            key,
            passphrase: text,
            ..
        } => Certificate::Pem {
            certificate: files.real(FileUse::Certificate, certificate),
            key: files.real(FileUse::Certificate, key),
            passphrase: passphrase(filling, text),
        },
        ClientCertificate::Pfx {
            file,
            passphrase: text,
            ..
        } => Certificate::Pfx {
            file: files.real(FileUse::Certificate, file),
            passphrase: passphrase(filling, text),
        },
    });
    of_the_proxy.secrets.append(&mut kept_here.secrets);
    SendSettings {
        http: written.http,
        timeout: (written.timeout_ms > 0).then(|| Duration::from_millis(written.timeout_ms)),
        proxy,
        follow_redirects: written.follow_redirects,
        most_redirects: written.most_redirects,
        keep_method: written.keep_method,
        send_auth_to_other_hosts: written.send_auth_to_other_hosts,
        drop_referer: written.drop_referer,
        encode_url: written.encode_url,
        strict_http: written.strict_http,
        verify_tls: written.verify_tls,
        client_certificate,
        server_cipher_order: written.server_cipher_order,
        tls_versions_off: written.tls_versions_off.iter().copied().collect(),
        ciphers: written.ciphers.clone(),
    }
}

fn certificates(
    on_screen: &OnScreen,
    request: &Request,
    settings: &SendSettings,
) -> Option<Carried> {
    let written = match request.settings.client_certificate.as_ref()? {
        ClientCertificate::Pem { certificate, .. } => certificate,
        ClientCertificate::Pfx { file, .. } => file,
    };
    let real = match settings.client_certificate.as_ref()? {
        Certificate::Pem { certificate, .. } => certificate,
        Certificate::Pfx { file, .. } => file,
    };
    Some(Carried::Certificate {
        document: on_screen.own.path.clone(),
        row: None,
        file: real.to_string_lossy().into_owned(),
        written: written.clone(),
        is_elsewhere: false,
    })
}

pub(crate) fn is_safe_route(settings: &SendSettings) -> bool {
    settings.verify_tls && !matches!(settings.proxy, Proxy::Custom { .. })
}

fn sends_auth_on(settings: &SendSettings) -> bool {
    settings.follow_redirects && settings.send_auth_to_other_hosts
}

pub(crate) fn stays_with_its_server(settings: &SendSettings) -> bool {
    is_safe_route(settings) && !sends_auth_on(settings)
}

fn through(proxy: &Proxy) -> Through {
    match proxy {
        Proxy::System => Through::TheProxyOfThisComputer,
        Proxy::Off => Through::NoProxy,
        Proxy::Custom { url, bypass, .. } => {
            Through::proxy(url, bypass.clone()).unwrap_or_else(|_| Through::Proxy {
                server: origin_of_the_proxy(url),
                bypass: bypass.clone(),
            })
        }
    }
}

fn origin_of_the_proxy(url: &str) -> String {
    let (scheme, place) = url.split_once("://").unwrap_or(("http", url));
    let end = place.find(['/', '?', '#']).unwrap_or(place.len());
    let place = &place[..end];
    let host = place.rsplit_once('@').map_or(place, |(_, host)| host);
    format!("{scheme}://{host}")
}

pub(crate) fn usable(url: &str) -> Result<(String, Address), LoginProblem> {
    let url = url_text::with_scheme(url);
    let address = Address::of(&url).map_err(LoginProblem::BadAddress)?;
    Ok((url, address))
}
