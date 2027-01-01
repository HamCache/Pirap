use std::collections::BTreeSet;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use pirap_domain::request::AuthKind;
use pirap_domain::request::OAuth2Grant;
use pirap_domain::url_text::{form_encoded, pairs_in, with_params};
use pirap_domain::{
    Actor, Address, BranchKey, Carried, Delivery, DocPath, SecretMap, SecretSlot, SecretValue,
    Timestamp, TokenSlot, base64url, pkce,
};
use serde_json::{Map, Value};

use super::consent::Gate;
use super::dev_log::{AskedBy, RequestOrigin, Traced};
use super::scripts::Reached;
use super::{Notice, OpenDraft, SessionError, State, WorkspaceSession};
use crate::lock;
use crate::ports::{
    Answer, CallbackError, Consent, Credentials, Payload, SecretChanges, SendError, SendOrder,
    SendSettings, StopSwitch,
};
use crate::sending::{
    Load, Login, LoginProblem, PreparedLogin, SendPorts, SendProblem, deliveries_to,
    deliveries_to_the_browser, prepare_login, usable,
};

const SOONER_BY_MILLIS: i64 = 10_000;
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);
const WELL_KNOWN: &str = "/.well-known/openid-configuration";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenView {
    pub holder: DocPath,
    pub is_there: bool,
    pub is_for_this_login: bool,
    pub expires_at: Option<Timestamp>,
    pub can_refresh: bool,
}

#[derive(Default)]
pub(super) struct Logins {
    running: Mutex<BTreeSet<DocPath>>,
    ended: Condvar,
}

struct RunningLogin<'a> {
    logins: &'a Logins,
    holder: DocPath,
}

impl Logins {
    fn start(&self, holder: &DocPath, stop: &StopSwitch) -> Result<RunningLogin<'_>, LoginProblem> {
        let mut running = lock(&self.running);
        while running.contains(holder) {
            if stop.is_stopped() {
                return Err(LoginProblem::Stopped);
            }
            let waited = self.ended.wait_timeout(running, LOOK_AGAIN_AFTER);
            running = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        running.insert(holder.clone());
        Ok(RunningLogin {
            logins: self,
            holder: holder.clone(),
        })
    }
}

impl Drop for RunningLogin<'_> {
    fn drop(&mut self) {
        lock(&self.logins.running).remove(&self.holder);
        self.logins.ended.notify_all();
    }
}

struct Endpoints {
    auth_url: String,
    token_url: String,
    issuer: Option<String>,
}

struct Tokens {
    access: Option<String>,
    refresh: Option<String>,
    id: Option<String>,
    expires_at: Option<Timestamp>,
    had_a_wrong_id: bool,
    status: u16,
}

impl Tokens {
    fn chosen_by(&self, login: &Login) -> Result<&str, LoginProblem> {
        if self.had_a_wrong_id {
            return Err(LoginProblem::WrongIdToken);
        }
        let chosen = match login.token_slot() {
            TokenSlot::Id => &self.id,
            _ => &self.access,
        };
        let status = self.status;
        chosen.as_deref().ok_or(LoginProblem::NoToken { status })
    }

    fn is_empty(&self) -> bool {
        self.access.is_none() && self.refresh.is_none() && self.id.is_none()
    }

    fn keep_what_still_runs(&mut self, before: &SecretMap, now: Timestamp) {
        let running = |slot| {
            let is_running = end_of(before, slot).is_none_or(|end| end > now);
            let token = kept(before, slot).filter(|_| is_running);
            token.map(str::to_owned)
        };
        if self.access.is_none() {
            self.access = running(TokenSlot::Access);
            self.expires_at = end_of(before, TokenSlot::Access);
        }
        self.id = self.id.take().or_else(|| running(TokenSlot::Id));
    }
}

pub(super) struct Asking<'a> {
    pub session: &'a WorkspaceSession,
    pub ports: &'a SendPorts,
    pub login: &'a Login,
    pub settings: SendSettings,
    pub environment: Option<&'a DocPath>,
    pub to_the_proxy: &'a BTreeSet<Delivery>,
    pub gate: &'a Gate<'a>,
    pub reached: Option<&'a Reached>,
    pub stop: &'a StopSwitch,
    pub asked_by: AskedBy<'a>,
}

fn kept(tokens: &SecretMap, slot: TokenSlot) -> Option<&str> {
    let value = tokens.get(&SecretSlot::oauth2(slot))?;
    Some(value.expose()).filter(|text| !text.is_empty())
}

fn end_of(tokens: &SecretMap, slot: TokenSlot) -> Option<Timestamp> {
    if slot == TokenSlot::Id {
        return end_in(&claims_of(kept(tokens, slot)?)?);
    }
    let millis = kept(tokens, TokenSlot::ExpiresAt)?.parse().ok()?;
    Some(Timestamp::from_millis(millis))
}

fn end_in(claims: &Map<String, Value>) -> Option<Timestamp> {
    let seconds = claims.get("exp").and_then(whole_number)?;
    seconds.checked_mul(1000).map(Timestamp::from_millis)
}

fn is_for(login: &Login, tokens: &SecretMap) -> bool {
    kept(tokens, TokenSlot::MadeFor) == Some(login.made_for.to_string().as_str())
}

fn usable_token(login: &Login, tokens: &SecretMap, now: Timestamp) -> Option<SecretValue> {
    let token = kept(tokens, login.token_slot())?;
    let is_good = is_for(login, tokens) && !is_over(tokens, login.token_slot(), now);
    is_good.then(|| SecretValue::new(token))
}

fn view_of(login: &Login, tokens: &SecretMap) -> TokenView {
    TokenView {
        holder: login.holder.clone(),
        is_there: kept(tokens, login.token_slot()).is_some(),
        is_for_this_login: is_for(login, tokens),
        expires_at: end_of(tokens, login.token_slot()),
        can_refresh: kept(tokens, TokenSlot::Refresh).is_some(),
    }
}

fn needs_no_user(login: &Login) -> bool {
    matches!(
        login.oauth2.grant,
        OAuth2Grant::ClientCredentials | OAuth2Grant::Password
    )
}

fn is_over(tokens: &SecretMap, slot: TokenSlot, now: Timestamp) -> bool {
    end_of(tokens, slot).is_some_and(|end| end.as_millis() - SOONER_BY_MILLIS <= now.as_millis())
}

pub(super) fn for_a_login(settings: &SendSettings) -> SendSettings {
    SendSettings {
        follow_redirects: false,
        client_certificate: None,
        ..settings.clone()
    }
}

impl WorkspaceSession {
    pub fn token(&self, path: &DocPath) -> Result<TokenView, SendProblem> {
        let on_screen = self.state().on_screen(path)?;
        let PreparedLogin { login, .. } =
            prepare_login(&on_screen, self.around(None, &StopSwitch::default()))?;
        Ok(view_of(&login, &login.kept))
    }

    pub fn get_token(
        &self,
        ports: &SendPorts,
        path: &DocPath,
        actor: &Actor,
        consent: &dyn Consent,
        stop: &StopSwitch,
    ) -> Result<TokenView, SendProblem> {
        let on_screen = self.state().on_screen(path)?;
        let gate = Gate::new(self, consent, actor, on_screen.head.branch.clone());
        let PreparedLogin {
            login,
            settings,
            environment,
            to_the_proxy,
        } = prepare_login(&on_screen, self.around(Some(ports), stop))?;
        let _one_at_a_time = self.logins.start(&login.holder, stop)?;
        let asking = Asking {
            session: self,
            ports,
            login: &login,
            settings: for_a_login(&settings),
            environment: environment.as_ref(),
            to_the_proxy: &to_the_proxy,
            gate: &gate,
            reached: None,
            stop,
            asked_by: AskedBy {
                path,
                moves_seen: on_screen.moves_seen,
            },
        };
        let tokens = asking.ask()?;
        let kept = self.keep_token(&asking, tokens)?;
        Ok(view_of(&login, &kept))
    }

    pub fn forget_token(&self, path: &DocPath) -> Result<(), SendProblem> {
        let on_screen = self.state().on_screen(path)?;
        let (holder, data) = on_screen.auth().ok_or(LoginProblem::NoLogin)?;
        match AuthKind::of(data)? {
            AuthKind::OAuth2 | AuthKind::OpenIdConnect => {
                let asked_on = self.branch_of_the_press();
                Ok(self.work_on_private_files(|notices| {
                    if self.is_still_on(&asked_on) {
                        self.write_token(&holder.path, SecretMap::new(), &asked_on, notices)
                    } else {
                        Err(SessionError::BranchMoved)
                    }
                })?)
            }
            AuthKind::None
            | AuthKind::Bearer
            | AuthKind::Basic
            | AuthKind::ApiKey
            | AuthKind::Jwt
            | AuthKind::Digest
            | AuthKind::OAuth1
            | AuthKind::AwsSignature
            | AuthKind::Ntlm
            | AuthKind::Hawk
            | AuthKind::EdgeGrid => Err(LoginProblem::NoLogin.into()),
        }
    }

    pub(super) fn token_at_hand(&self, login: &Login) -> Result<Option<SecretValue>, LoginProblem> {
        self.usable_or_renewable(login, &login.kept)
    }

    fn usable_or_renewable(
        &self,
        login: &Login,
        tokens: &SecretMap,
    ) -> Result<Option<SecretValue>, LoginProblem> {
        let token = usable_token(login, tokens, self.app.clock.now());
        if token.is_some() {
            return Ok(token);
        }
        if !is_for(login, tokens) || kept(tokens, login.token_slot()).is_none() {
            return Err(LoginProblem::NeedsToken);
        }
        let can_be_renewed = kept(tokens, TokenSlot::Refresh).is_some() || needs_no_user(login);
        if login.oauth2.refreshes_itself && can_be_renewed {
            Ok(None)
        } else {
            Err(LoginProblem::TokenIsOver)
        }
    }

    pub(super) fn renewed_token(
        &self,
        path: &DocPath,
        asking: &Asking<'_>,
    ) -> Result<SecretValue, SendProblem> {
        let login = asking.login;
        let _one_at_a_time = self.logins.start(&login.holder, asking.stop)?;
        let (asked_on, seen) = (&asking.gate.branch, asking.asked_by.moves_seen);
        let now_kept = {
            let state = self.state();
            let is_here = state.head.branch == state.followed.now(asked_on);
            let path = state.path_after_the_moves(asked_on, path, seen);
            let on_screen = path.filter(|_| is_here);
            let on_screen = on_screen.and_then(|path| state.on_screen(&path).ok());
            on_screen.and_then(|now| now.auth().map(|(holder, _)| holder.token.clone()))
        };
        let now_kept = now_kept.unwrap_or_else(|| login.kept.clone());
        if let Some(token) = self.usable_or_renewable(login, &now_kept)? {
            return Ok(token);
        }
        let tokens = match kept(&now_kept, TokenSlot::Refresh) {
            Some(refresh) => asking.refresh(refresh, &now_kept)?,
            None => asking.ask()?,
        };
        let token = tokens.chosen_by(login).map(SecretValue::new);
        self.keep_token(asking, tokens)?;
        Ok(token?)
    }

    fn keep_token(&self, asking: &Asking<'_>, tokens: Tokens) -> Result<SecretMap, SessionError> {
        let login = asking.login;
        let end = tokens.expires_at.map(|end| end.as_millis().to_string());
        let values = [
            (TokenSlot::Access, tokens.access),
            (TokenSlot::Refresh, tokens.refresh),
            (TokenSlot::Id, tokens.id),
            (TokenSlot::ExpiresAt, end),
            (TokenSlot::MadeFor, Some(login.made_for.to_string())),
        ];
        let given = values.into_iter().filter_map(|(slot, value)| {
            let value = value.filter(|value| !value.is_empty())?;
            Some((SecretSlot::oauth2(slot), SecretValue::new(value)))
        });
        let given: SecretMap = given.collect();
        self.work_on_private_files(|notices| {
            let (asked_on, seen) = (&asking.gate.branch, asking.asked_by.moves_seen);
            let holder = self
                .state()
                .path_after_the_moves(asked_on, &login.holder, seen);
            match holder {
                Some(holder) => self.write_token(&holder, given.clone(), asked_on, notices),
                None => Ok(()),
            }
        })?;
        Ok(given)
    }

    fn write_token(
        &self,
        holder: &DocPath,
        set: SecretMap,
        asked_on: &BranchKey,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SessionError> {
        let slots = TokenSlot::ALL.map(SecretSlot::oauth2);
        let is_here = self.is_still_on(asked_on);
        let (is_only_a_draft, was_ever_saved) = {
            let state = self.state();
            let draft = if is_here {
                state.drafts.get(holder)
            } else {
                let key = (state.followed.now(asked_on), holder.clone());
                state.drafts_elsewhere.get(&key)
            };
            let was_ever_saved = draft.is_none_or(|open| open.draft.base.is_some());
            let has_a_file = if is_here {
                state.documents.contains_key(holder)
            } else {
                was_ever_saved
            };
            (draft.is_some() && !has_a_file, was_ever_saved)
        };
        if is_only_a_draft {
            self.state().change_draft_on(asked_on, holder, |open| {
                open.edited.retain(|slot, _| !slots.contains(slot));
                open.edited.extend(set.clone());
            });
            self.write_what_waits(notices)?;
            if !was_ever_saved {
                return Ok(());
            }
        }
        let remove = slots.iter().filter(|slot| !set.contains_key(*slot));
        let changes = SecretChanges {
            remove: remove.cloned().collect(),
            set,
        };
        self.documents.change_secrets(holder, changes)?;
        if !is_only_a_draft {
            self.state().change_draft_on(asked_on, holder, |open| {
                open.edited.retain(|slot, _| !slots.contains(slot));
            });
        }
        self.reload(std::slice::from_ref(holder), notices);
        Ok(())
    }
}

impl State {
    fn change_draft_on(
        &mut self,
        asked_on: &BranchKey,
        path: &DocPath,
        change: impl FnOnce(&mut OpenDraft),
    ) {
        let branch = self.followed.now(asked_on);
        if branch == self.head.branch {
            return self.change_draft(path, change);
        }
        let revision = self.next_revision();
        if let Some(open) = self.drafts_elsewhere.get_mut(&(branch, path.clone())) {
            change(open);
            open.revision = revision;
            self.secrets_changed();
        }
    }
}

impl Asking<'_> {
    fn ask(&self) -> Result<Tokens, SendProblem> {
        let tokens = self.ask_as_granted()?;
        tokens.chosen_by(self.login)?;
        Ok(tokens)
    }

    fn ask_as_granted(&self) -> Result<Tokens, SendProblem> {
        let login = &self.login.oauth2;
        if login.client_id.is_empty() {
            return Err(LoginProblem::NotFilled("client_id").into());
        }
        let endpoints = self.endpoints()?;
        match login.grant {
            OAuth2Grant::ClientCredentials => {
                let carried = self.login.carried_by(&["token_url", "scope"]);
                self.exchange(
                    &endpoints,
                    "client_credentials",
                    self.scope(),
                    None,
                    carried,
                )
            }
            OAuth2Grant::Password => {
                let mut fields = vec![
                    ("username".to_owned(), login.username.clone()),
                    ("password".to_owned(), login.password.expose().to_owned()),
                ];
                fields.extend(self.scope());
                let carried = ["token_url", "scope", "username", "password"];
                let carried = self.login.carried_by(&carried);
                self.exchange(&endpoints, "password", fields, None, carried)
            }
            OAuth2Grant::AuthorizationCodeWithPkce
            | OAuth2Grant::AuthorizationCode
            | OAuth2Grant::Implicit => self.ask_in_the_browser(&endpoints),
        }
    }

    fn agree(&self, to: &Address, mut carried: Load) -> Result<(), SendProblem> {
        carried.extend(
            self.reached
                .and_then(|reached| reached.carried_to(to, &self.settings)),
        );
        let mut deliveries = deliveries_to(to, &self.settings, carried.to(to), self.environment);
        deliveries.extend(self.to_the_proxy.iter().cloned());
        self.pass(&deliveries)
    }

    fn pass(&self, deliveries: &BTreeSet<Delivery>) -> Result<(), SendProblem> {
        self.gate.pass(deliveries, self.stop).map_err(|problem| {
            let was_stopped = self.check_stop().err();
            was_stopped.map_or(problem, SendProblem::from)
        })
    }

    fn is_openid(&self) -> bool {
        self.login.discovery_url.is_some()
    }

    fn scope(&self) -> Vec<(String, String)> {
        let written = self.login.oauth2.scope.trim();
        let has_openid = written.split_whitespace().any(|scope| scope == "openid");
        let scope = match (self.is_openid() && !has_openid, written) {
            (true, "") => "openid".to_owned(),
            (true, written) => format!("openid {written}"),
            (false, written) => written.to_owned(),
        };
        let scope = (!scope.is_empty()).then(|| ("scope".to_owned(), scope));
        scope.into_iter().collect()
    }

    fn random_text(&self) -> String {
        base64url::encode(&self.ports.random.bytes())
    }

    fn endpoints(&self) -> Result<Endpoints, SendProblem> {
        let login = &self.login.oauth2;
        let mut endpoints = Endpoints {
            auth_url: login.auth_url.clone(),
            token_url: login.token_url.clone(),
            issuer: None,
        };
        let Some(discovery) = &self.login.discovery_url else {
            return Ok(endpoints);
        };
        if discovery.trim().is_empty() {
            return Err(LoginProblem::NotFilled("discovery_url").into());
        }
        let (url, address) = usable(discovery)?;
        self.agree(&address, self.login.carried_by(&["discovery_url"]))?;
        let order = self.order("GET", url.clone(), Credentials::None, Payload::Empty);
        let answer = self.send(&order)?;
        let found = json_object(&answer).filter(|_| answer.status == 200);
        let found = found.ok_or(LoginProblem::BadDiscovery)?;
        let text = |field: &str| found.get(field).and_then(Value::as_str);
        let issuer = text("issuer").ok_or(LoginProblem::BadDiscovery)?;
        if format!("{}{WELL_KNOWN}", issuer.trim_end_matches('/')) != url {
            return Err(LoginProblem::WrongIssuer.into());
        }
        let endpoint = |field: &str| {
            let found = text(field).unwrap_or_default();
            let is_as_safe = found.is_empty()
                || usable(found).is_ok_and(|(_, found)| found.is_tls || !address.is_tls);
            is_as_safe
                .then(|| found.to_owned())
                .ok_or(LoginProblem::BadDiscovery)
        };
        if endpoints.auth_url.is_empty() {
            endpoints.auth_url = endpoint("authorization_endpoint")?;
        }
        if endpoints.token_url.is_empty() {
            endpoints.token_url = endpoint("token_endpoint")?;
        }
        endpoints.issuer = Some(issuer.to_owned());
        Ok(endpoints)
    }

    fn ask_in_the_browser(&self, endpoints: &Endpoints) -> Result<Tokens, SendProblem> {
        let login = &self.login.oauth2;
        if endpoints.auth_url.is_empty() {
            return Err(LoginProblem::NotFilled("auth_url").into());
        }
        let is_implicit = login.grant == OAuth2Grant::Implicit;
        if !is_implicit && endpoints.token_url.is_empty() {
            return Err(LoginProblem::NotFilled("token_url").into());
        }
        if login.callback_url.is_empty() {
            return Err(LoginProblem::NotFilled("callback_url").into());
        }
        let (callback_url, callback) =
            usable(&login.callback_url).map_err(|_| LoginProblem::BadCallback)?;
        if callback.is_tls || !callback.is_on_this_computer() {
            return Err(LoginProblem::BadCallback.into());
        }
        let (auth_url, address) = usable(&endpoints.auth_url)?;
        let state = if login.state.is_empty() {
            self.random_text()
        } else {
            format!("{}.{}", login.state, self.random_text())
        };
        let verifier = (login.grant == OAuth2Grant::AuthorizationCodeWithPkce)
            .then(|| pkce::verifier(&self.ports.random.bytes()));
        let nonce = self.is_openid().then(|| self.random_text());
        let response = match (is_implicit, self.is_openid()) {
            (false, _) => "code",
            (true, false) => "token",
            (true, true) => "id_token token",
        };
        let mut fields = vec![
            ("response_type", response.to_owned()),
            ("client_id", login.client_id.clone()),
            ("redirect_uri", callback_url.clone()),
            ("state", state.clone()),
        ];
        if let Some(verifier) = &verifier {
            let (method, challenge) = if login.plain_challenge {
                ("plain", verifier.clone())
            } else {
                ("S256", pkce::challenge(verifier))
            };
            fields.push(("code_challenge", challenge));
            fields.push(("code_challenge_method", method.to_owned()));
        }
        fields.extend(nonce.clone().map(|nonce| ("nonce", nonce)));
        let fields = fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value));
        let encoded: Vec<(String, String)> = fields
            .chain(self.scope())
            .map(|(name, value)| (name, form_encoded(&value)))
            .collect();
        let on_the_page = ["auth_url", "client_id", "callback_url", "scope", "state"];
        let carried = self.login.carried_by(&on_the_page);
        self.pass(&deliveries_to_the_browser(
            &address,
            carried.to(&address),
            self.environment,
        ))?;
        let waiting = self
            .ports
            .callbacks
            .listen(&callback, &state)
            .map_err(from_callback)?;
        self.check_stop()?;
        self.ports
            .browser
            .open_page(&with_params(&auth_url, &encoded, false))
            .map_err(LoginProblem::from)?;
        let answered = waiting.wait(self.stop).map_err(from_callback)?;
        self.check_stop()?;
        let answered: Map<String, Value> = answered
            .into_iter()
            .map(|(name, value)| (name, Value::String(value)))
            .collect();
        let text = |field: &str| answered.get(field).and_then(Value::as_str);
        if text("state") != Some(state.as_str()) {
            return Err(LoginProblem::WrongState.into());
        }
        let is_another = |issuer: &String| text("iss").is_some_and(|other| other != issuer);
        if endpoints.issuer.as_ref().is_some_and(is_another) {
            return Err(LoginProblem::WrongIssuer.into());
        }
        self.check_refusal(&answered)?;
        if is_implicit {
            return Ok(self.read_tokens(&answered, 200, endpoints, nonce.as_deref()));
        }
        let code = text("code").ok_or(LoginProblem::NoToken { status: 200 })?;
        let mut fields = vec![
            ("code".to_owned(), code.to_owned()),
            ("redirect_uri".to_owned(), callback_url),
        ];
        fields.extend(verifier.map(|verifier| ("code_verifier".to_owned(), verifier)));
        let carried = self.login.carried_by(&["token_url", "callback_url"]);
        let nonce = nonce.as_deref();
        self.exchange(endpoints, "authorization_code", fields, nonce, carried)
    }

    fn refresh(&self, refresh: &str, before: &SecretMap) -> Result<Tokens, SendProblem> {
        let login = &self.login.oauth2;
        let endpoints = if login.refresh_url.is_empty() {
            self.endpoints()?
        } else {
            Endpoints {
                auth_url: String::new(),
                token_url: login.refresh_url.clone(),
                issuer: None,
            }
        };
        let mut carried = self.login.carried_by(&["refresh_url"]);
        if login.refresh_url.is_empty() {
            carried.add(self.login.carried_by(&["token_url"]));
        }
        carried.insert(Carried::Secret {
            document: self.login.holder.clone(),
            slot: SecretSlot::oauth2(TokenSlot::Refresh),
        });
        let fields = vec![("refresh_token".to_owned(), refresh.to_owned())];
        let mut tokens = self.exchange(&endpoints, "refresh_token", fields, None, carried)?;
        if tokens.is_empty() {
            let status = tokens.status;
            return Err(if tokens.had_a_wrong_id {
                LoginProblem::WrongIdToken.into()
            } else {
                LoginProblem::NoToken { status }.into()
            });
        }
        tokens.refresh.get_or_insert_with(|| refresh.to_owned());
        tokens.keep_what_still_runs(before, self.session.app.clock.now());
        Ok(tokens)
    }

    fn exchange(
        &self,
        endpoints: &Endpoints,
        grant: &str,
        fields: Vec<(String, String)>,
        nonce: Option<&str>,
        mut carried: Load,
    ) -> Result<Tokens, SendProblem> {
        let login = &self.login.oauth2;
        if endpoints.token_url.is_empty() {
            return Err(LoginProblem::NotFilled("token_url").into());
        }
        let (url, address) = usable(&endpoints.token_url)?;
        let of_every_grant = ["client_id", "client_secret", "more_token_fields"];
        carried.add(self.login.carried_by(&of_every_grant));
        self.agree(&address, carried)?;
        let secret = login.client_secret.expose();
        let mut form = vec![("grant_type".to_owned(), grant.to_owned())];
        form.extend(fields);
        let credentials = if login.sends_client_in_body || secret.is_empty() {
            form.push(("client_id".to_owned(), login.client_id.clone()));
            if !secret.is_empty() {
                form.push(("client_secret".to_owned(), secret.to_owned()));
            }
            Credentials::None
        } else {
            Credentials::Basic {
                username: form_encoded(&login.client_id),
                password: SecretValue::new(form_encoded(secret)),
            }
        };
        form.extend(login.more_token_fields.iter().cloned());
        let order = self.order("POST", url, credentials, Payload::Form(form));
        let answer = self.send(&order)?;
        let read = json_object(&answer).or_else(|| form_object(&answer));
        let read = read.unwrap_or_default();
        self.check_refusal(&read)?;
        if !(200..300).contains(&answer.status) {
            return Err(LoginProblem::NoToken {
                status: answer.status,
            }
            .into());
        }
        Ok(self.read_tokens(&read, answer.status, endpoints, nonce))
    }

    fn order(
        &self,
        method: &str,
        url: String,
        credentials: Credentials,
        payload: Payload,
    ) -> SendOrder {
        SendOrder {
            method: method.to_owned(),
            url,
            headers: vec![("Accept".to_owned(), "application/json".to_owned())],
            private_headers: Vec::new(),
            added_headers_off: Vec::new(),
            credentials,
            payload,
            is_payload_private: true,
            settings: self.settings.clone(),
            cookies: None,
        }
    }

    fn send(&self, order: &SendOrder) -> Result<Answer, LoginProblem> {
        self.check_stop()?;
        let secrets = self.login.known.secrets.clone();
        let traced = Traced::new(self.session, RequestOrigin::Token, self.asked_by, secrets);
        let answer = traced.send(self.ports.sender.as_ref(), order, self.stop);
        answer.map_err(|error| match error {
            SendError::Stopped => LoginProblem::Stopped,
            error => LoginProblem::NotAnswered(error),
        })
    }

    fn check_stop(&self) -> Result<(), LoginProblem> {
        if self.stop.is_stopped() {
            Err(LoginProblem::Stopped)
        } else {
            Ok(())
        }
    }

    fn check_refusal(&self, answered: &Map<String, Value>) -> Result<(), LoginProblem> {
        const MOST_CHARACTERS: usize = 500;

        let text = |field: &str| {
            let text = answered.get(field).and_then(Value::as_str);
            let text = text.unwrap_or_default();
            let hidden = self.session.hide_used(text, &self.login.known.secrets);
            hidden
                .as_str()
                .chars()
                .take(MOST_CHARACTERS)
                .collect::<String>()
        };
        match answered.get("error") {
            None | Some(Value::Null) => Ok(()),
            Some(_) => Err(LoginProblem::Refused {
                error: text("error"),
                description: text("error_description"),
            }),
        }
    }

    fn read_tokens(
        &self,
        read: &Map<String, Value>,
        status: u16,
        endpoints: &Endpoints,
        nonce: Option<&str>,
    ) -> Tokens {
        let text = |field: &str| {
            let text = read.get(field).and_then(Value::as_str);
            text.filter(|text| !text.is_empty()).map(str::to_owned)
        };
        let now = self.session.app.clock.now().as_millis();
        let after = |seconds: i64| now.checked_add(seconds.checked_mul(1000)?);
        let id = text("id_token");
        let is_wrong =
            |id: &String| self.is_openid() && !self.is_the_right_id_token(id, endpoints, nonce);
        let had_a_wrong_id = id.as_ref().is_some_and(is_wrong);
        Tokens {
            access: text("access_token"),
            refresh: text("refresh_token"),
            id: id.filter(|_| !had_a_wrong_id),
            expires_at: read
                .get("expires_in")
                .and_then(whole_number)
                .and_then(after)
                .map(Timestamp::from_millis),
            had_a_wrong_id,
            status,
        }
    }

    fn is_the_right_id_token(
        &self,
        token: &str,
        endpoints: &Endpoints,
        nonce: Option<&str>,
    ) -> bool {
        let Some(claims) = claims_of(token) else {
            return false;
        };
        let text = |field: &str| claims.get(field).and_then(Value::as_str);
        let client = self.login.oauth2.client_id.as_str();
        let is_for_the_client = match claims.get("aud") {
            Some(Value::String(one)) => one == client,
            Some(Value::Array(all)) => all.iter().any(|one| one.as_str() == Some(client)),
            _ => false,
        };
        let is_from_the_issuer =
            (endpoints.issuer.as_deref()).is_none_or(|issuer| text("iss") == Some(issuer));
        let has_the_nonce = nonce.is_none_or(|nonce| text("nonce") == Some(nonce));
        let is_running = end_in(&claims).is_some_and(|end| end > self.session.app.clock.now());
        is_for_the_client && is_from_the_issuer && has_the_nonce && is_running
    }
}

fn from_callback(error: CallbackError) -> LoginProblem {
    match error {
        CallbackError::Stopped => LoginProblem::Stopped,
        error => LoginProblem::Callback(error),
    }
}

fn json_object(answer: &Answer) -> Option<Map<String, Value>> {
    match serde_json::from_slice(&answer.body) {
        Ok(Value::Object(object)) => Some(object),
        Ok(_) | Err(_) => None,
    }
}

fn form_object(answer: &Answer) -> Option<Map<String, Value>> {
    let text = std::str::from_utf8(&answer.body).ok()?;
    let pairs = pairs_in(text.trim()).into_iter();
    let read: Map<String, Value> = pairs
        .map(|(name, value)| (name, Value::String(value)))
        .collect();
    let is_an_answer = read.contains_key("access_token") || read.contains_key("error");
    is_an_answer.then_some(read)
}

fn whole_number(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse().ok(),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

fn claims_of(token: &str) -> Option<Map<String, Value>> {
    let payload = token.split('.').nth(1)?;
    match serde_json::from_slice(&base64url::decode(payload)?) {
        Ok(Value::Object(claims)) => Some(claims),
        Ok(_) | Err(_) => None,
    }
}
