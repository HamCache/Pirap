use openssl::hash::MessageDigest;
use pirap_application::ports::SendError;
use pirap_domain::request::{DigestAlgorithm, DigestLogin};

use super::added::Added;
use super::challenge::{Challenge, challenges};
use super::crypto::hash;
use super::encoding::{hex, quoted};
use super::{Moment, Next, path_and_query, refused};
use crate::wire::Unsigned;

const MOST_STALE_ANSWERS: u8 = 3;

#[derive(Default)]
pub struct Talk {
    session: Option<Session>,
    is_answering: bool,
    stale_answers: u8,
}

struct Session {
    question: Question,
    client_nonce: Option<String>,
    uses: u32,
}

struct Question {
    realm: String,
    nonce: String,
    opaque: Option<String>,
    algorithm: Option<DigestAlgorithm>,
    qop: Option<Qop>,
    hides_username: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Qop {
    Auth,
    AuthInt,
}

impl Qop {
    fn key(self) -> &'static str {
        match self {
            Self::Auth => "auth",
            Self::AuthInt => "auth-int",
        }
    }

    fn among(offered: &str) -> Option<Self> {
        let is_offered = |qop: &Self| {
            let mut offered = offered.split(',');
            offered.any(|one| one.trim().eq_ignore_ascii_case(qop.key()))
        };
        [Self::Auth, Self::AuthInt].into_iter().find(is_offered)
    }
}

impl Talk {
    pub fn sign(
        &mut self,
        login: &DigestLogin,
        request: &mut Unsigned<'_>,
        moment: &Moment,
        added: &mut Added,
    ) -> Result<(), SendError> {
        if self.session.is_none() {
            self.session = Question::typed(login)?.map(Session::new);
        }
        let Some(session) = &mut self.session else {
            return Ok(());
        };
        let value = session.answer(login, request, moment)?;
        added.authorization(request, &value)
    }

    pub fn answer(
        &mut self,
        login: &DigestLogin,
        status: u16,
        headers: &[(String, String)],
    ) -> Result<Next, SendError> {
        let was_answering = std::mem::take(&mut self.is_answering);
        if status != 401 {
            self.stale_answers = 0;
            return Ok(Next::Done);
        }
        let found = challenges(headers);
        let Some((challenge, question)) = Question::asked(login, &found)? else {
            return Ok(Next::Done);
        };
        let is_stale = is_stale(challenge);
        let session = self.session.as_ref();
        let has_replaced_the_typed_nonce = !login.nonce.is_empty()
            && session.is_some_and(|session| session.question.nonce != login.nonce);
        let repeats_the_typed_nonce = is_stale && question.nonce == login.nonce;
        let gives_up = repeats_the_typed_nonce
            || was_answering
                && (!is_stale
                    || has_replaced_the_typed_nonce
                    || self.stale_answers >= MOST_STALE_ANSWERS);
        if login.never_retries || gives_up {
            self.stale_answers = 0;
            return Ok(Next::Done);
        }
        if was_answering {
            self.stale_answers += 1;
        }
        self.session = Some(Session::new(question));
        self.is_answering = true;
        Ok(Next::SendAgain {
            on_the_same_connection: false,
        })
    }
}

impl Question {
    fn typed(login: &DigestLogin) -> Result<Option<Self>, SendError> {
        if login.realm.is_empty() || login.nonce.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            realm: login.realm.clone(),
            nonce: login.nonce.clone(),
            opaque: typed(&login.opaque),
            algorithm: login.algorithm,
            qop: typed_qop(login)?,
            hides_username: false,
        }))
    }

    fn asked<'a>(
        login: &DigestLogin,
        found: &'a [Challenge],
    ) -> Result<Option<(&'a Challenge, Self)>, SendError> {
        let typed_qop = typed_qop(login)?;
        let mut digests = found
            .iter()
            .filter(|one| one.scheme.eq_ignore_ascii_case("digest"));
        Ok(digests.find_map(|challenge| {
            let question = Self::read(login, typed_qop, challenge)?;
            Some((challenge, question))
        }))
    }

    fn read(login: &DigestLogin, typed_qop: Option<Qop>, challenge: &Challenge) -> Option<Self> {
        let offered = challenge.value("algorithm").map(|name| {
            let mut known = DigestAlgorithm::ALL.iter().copied();
            known.find(|algorithm| algorithm.key().eq_ignore_ascii_case(name))
        });
        let algorithm = match (login.algorithm, offered) {
            (Some(typed), _) => Some(typed),
            (None, Some(None)) => return None,
            (None, Some(known)) => known,
            (None, None) => None,
        };
        let qop = match (typed_qop, challenge.value("qop")) {
            (Some(typed), _) => Some(typed),
            (None, Some(offered)) => Some(Qop::among(offered)?),
            (None, None) => None,
        };
        let sent = |name: &str| challenge.value(name).map(str::to_owned);
        let (nonce, opaque) = if is_stale(challenge) && !login.nonce.is_empty() {
            (sent("nonce")?, sent("opaque"))
        } else {
            (
                typed(&login.nonce).or_else(|| sent("nonce"))?,
                typed(&login.opaque).or_else(|| sent("opaque")),
            )
        };
        Some(Self {
            realm: typed(&login.realm)
                .or_else(|| sent("realm"))
                .unwrap_or_default(),
            nonce,
            opaque,
            algorithm,
            qop,
            hides_username: challenge
                .value("userhash")
                .is_some_and(|hides| hides.eq_ignore_ascii_case("true")),
        })
    }
}

fn is_stale(challenge: &Challenge) -> bool {
    challenge
        .value("stale")
        .is_some_and(|stale| stale.eq_ignore_ascii_case("true"))
}

fn typed(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

fn typed_qop(login: &DigestLogin) -> Result<Option<Qop>, SendError> {
    if login.qop.trim().is_empty() {
        return Ok(None);
    }
    let qop = Qop::among(&login.qop);
    qop.map(Some)
        .ok_or_else(|| refused("qop of Digest is auth or auth-int"))
}

impl Session {
    fn new(question: Question) -> Self {
        Self {
            question,
            client_nonce: None,
            uses: 0,
        }
    }

    fn answer(
        &mut self,
        login: &DigestLogin,
        request: &Unsigned<'_>,
        moment: &Moment,
    ) -> Result<String, SendError> {
        self.uses = self.uses.saturating_add(1);
        let client_nonce = self
            .client_nonce
            .get_or_insert_with(|| typed(&login.client_nonce).unwrap_or_else(|| moment.nonce()));
        let count = typed(&login.nonce_count).unwrap_or_else(|| format!("{:08x}", self.uses));
        let question = &self.question;
        let (kind, is_session) = digest_of(question.algorithm)?;
        let digest = |text: String| Ok::<_, SendError>(hex(&hash(kind, text.as_bytes())?));

        let (realm, nonce) = (&question.realm, &question.nonce);
        let target = path_and_query(request);
        let mut secret = digest(format!(
            "{}:{realm}:{}",
            login.username,
            login.password.expose()
        ))?;
        if is_session {
            secret = digest(format!("{secret}:{nonce}:{client_nonce}"))?;
        }
        let action = match question.qop {
            Some(Qop::AuthInt) => {
                let body = hex(&request.body.digest(kind)?);
                digest(format!("{}:{target}:{body}", request.method))?
            }
            Some(Qop::Auth) | None => digest(format!("{}:{target}", request.method))?,
        };
        let response = match question.qop {
            Some(qop) => digest(format!(
                "{secret}:{nonce}:{count}:{client_nonce}:{}:{action}",
                qop.key()
            ))?,
            None => digest(format!("{secret}:{nonce}:{action}"))?,
        };

        let username = if question.hides_username {
            digest(format!("{}:{realm}", login.username))?
        } else {
            login.username.clone()
        };
        let mut parts = vec![
            format!("username={}", quoted(&username)),
            format!("realm={}", quoted(realm)),
            format!("nonce={}", quoted(nonce)),
            format!("uri={}", quoted(&target)),
        ];
        if let Some(algorithm) = question.algorithm {
            parts.push(format!("algorithm={}", algorithm.key()));
        }
        if let Some(qop) = question.qop {
            parts.push(format!("qop={}", qop.key()));
            parts.push(format!("nc={count}"));
        }
        if question.qop.is_some() || is_session {
            parts.push(format!("cnonce={}", quoted(client_nonce)));
        }
        parts.push(format!("response=\"{response}\""));
        if let Some(opaque) = &question.opaque {
            parts.push(format!("opaque={}", quoted(opaque)));
        }
        if question.hides_username {
            parts.push("userhash=true".to_owned());
        }
        Ok(format!("Digest {}", parts.join(", ")))
    }
}

fn digest_of(algorithm: Option<DigestAlgorithm>) -> Result<(MessageDigest, bool), SendError> {
    let half = || {
        MessageDigest::from_name("SHA512-256")
            .ok_or_else(|| refused("OpenSSL does not know SHA-512-256"))
    };
    Ok(match algorithm {
        None | Some(DigestAlgorithm::Md5) => (MessageDigest::md5(), false),
        Some(DigestAlgorithm::Md5Session) => (MessageDigest::md5(), true),
        Some(DigestAlgorithm::Sha256) => (MessageDigest::sha256(), false),
        Some(DigestAlgorithm::Sha256Session) => (MessageDigest::sha256(), true),
        Some(DigestAlgorithm::Sha512Half) => (half()?, false),
        Some(DigestAlgorithm::Sha512HalfSession) => (half()?, true),
    })
}
