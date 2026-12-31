use md4::{Digest, Md4};
use openssl::hash::MessageDigest;
use pirap_application::ports::SendError;
use pirap_domain::request::NtlmLogin;

use super::added::Added;
use super::challenge::challenges;
use super::crypto::hmac;
use super::encoding::{base64, from_base64};
use super::{Moment, Next};
use crate::wire::Unsigned;

const SIGNATURE: &[u8; 8] = b"NTLMSSP\0";
const UNICODE: u32 = 0x1;
const OEM: u32 = 0x2;
const ASKS_FOR_THE_TARGET: u32 = 0x4;
const NTLM: u32 = 0x200;
const NAMES_THE_DOMAIN: u32 = 0x1000;
const NAMES_THE_WORKSTATION: u32 = 0x2000;
const ALWAYS_SIGN: u32 = 0x8000;
const EXTENDED_SECURITY: u32 = 0x8_0000;
const TARGET_INFO: u32 = 0x80_0000;
const KEY_OF_128_BITS: u32 = 0x2000_0000;
const KEY_OF_56_BITS: u32 = 0x8000_0000;
const USUAL_FLAGS: u32 = UNICODE
    | ASKS_FOR_THE_TARGET
    | NTLM
    | ALWAYS_SIGN
    | EXTENDED_SECURITY
    | KEY_OF_128_BITS
    | KEY_OF_56_BITS;

const TIME_OF_THE_SERVER: u16 = 7;
const SECONDS_FROM_1601_TO_1970: i64 = 11_644_473_600;

#[derive(Default)]
pub struct Talk {
    scheme: &'static str,
    step: Step,
}

#[derive(Default)]
enum Step {
    #[default]
    Quiet,
    Offer,
    Answer(Challenge),
    Answered,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Challenge {
    flags: u32,
    nonce: [u8; 8],
    target_info: Vec<u8>,
}

pub(super) struct Answer {
    pub(super) lan_manager: Vec<u8>,
    pub(super) nt: Vec<u8>,
}

impl Talk {
    pub fn sign(
        &mut self,
        login: &NtlmLogin,
        request: &mut Unsigned<'_>,
        moment: &Moment,
        added: &mut Added,
    ) -> Result<(), SendError> {
        let message = match &self.step {
            Step::Quiet => return Ok(()),
            Step::Answered => {
                self.step = Step::Quiet;
                return Ok(());
            }
            Step::Offer => offer(login),
            Step::Answer(challenge) => {
                let message = answer(login, challenge, moment)?;
                self.step = Step::Answered;
                message
            }
        };
        added.authorization(request, &format!("{} {}", self.scheme, base64(&message)))
    }

    pub fn answer(
        &mut self,
        login: &NtlmLogin,
        status: u16,
        headers: &[(String, String)],
    ) -> Result<Next, SendError> {
        let step = std::mem::take(&mut self.step);
        if status != 401 || login.never_retries {
            return Ok(Next::Done);
        }
        let found = challenges(headers);
        let offered = ["NTLM", "Negotiate"].into_iter().find_map(|scheme| {
            let mut found = found.iter();
            let challenge = found.find(|one| one.scheme.eq_ignore_ascii_case(scheme))?;
            Some((scheme, challenge.token.as_deref()))
        });
        let Some((scheme, token)) = offered else {
            return Ok(Next::Done);
        };
        match (step, token) {
            (Step::Quiet, _) => {
                self.scheme = scheme;
                self.step = Step::Offer;
                Ok(Next::SendAgain {
                    on_the_same_connection: false,
                })
            }
            (Step::Offer, Some(token)) => {
                let challenge = from_base64(token).and_then(|bytes| Challenge::read(&bytes));
                let challenge = challenge.ok_or_else(|| {
                    SendError::BadAnswer("the NTLM challenge cannot be read".to_owned())
                })?;
                self.step = Step::Answer(challenge);
                Ok(Next::SendAgain {
                    on_the_same_connection: true,
                })
            }
            (Step::Offer, None) | (Step::Answer(_) | Step::Answered, _) => Ok(Next::Done),
        }
    }
}

impl Challenge {
    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        if !bytes.starts_with(SIGNATURE) || number(bytes, 8)? != 2 {
            return None;
        }
        let flags = number(bytes, 20)?;
        let nonce = bytes.get(24..32)?.try_into().ok()?;
        let target_info = if flags & TARGET_INFO == 0 {
            Vec::new()
        } else {
            let size = usize::from(short(bytes, 40)?);
            let start = usize::try_from(number(bytes, 44)?).ok()?;
            bytes.get(start..start.checked_add(size)?)?.to_vec()
        };
        Some(Self {
            flags,
            nonce,
            target_info,
        })
    }

    fn time(&self) -> Option<[u8; 8]> {
        let mut rest = self.target_info.as_slice();
        loop {
            let (kind, size) = (short(rest, 0)?, usize::from(short(rest, 2)?));
            let value = rest.get(4..4 + size)?;
            match kind {
                0 => return None,
                TIME_OF_THE_SERVER => return value.try_into().ok(),
                _ => rest = &rest[4 + size..],
            }
        }
    }
}

fn short(bytes: &[u8], at: usize) -> Option<u16> {
    let pair = bytes.get(at..at + 2)?;
    Some(u16::from_le_bytes(pair.try_into().ok()?))
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes(four.try_into().ok()?))
}

fn user_and_domain(login: &NtlmLogin) -> (&str, &str) {
    match login.username.split_once('\\') {
        Some((domain, user)) if login.domain.is_empty() => (user, domain),
        Some((_, user)) => (user, &login.domain),
        None => (&login.username, &login.domain),
    }
}

fn offer(login: &NtlmLogin) -> Vec<u8> {
    let (_, domain) = user_and_domain(login);
    let plain = |text: &str| {
        if text.is_ascii() {
            text.to_uppercase()
        } else {
            String::new()
        }
    };
    let (domain, workstation) = (plain(domain), plain(&login.workstation));
    let mut flags = USUAL_FLAGS | OEM;
    if !domain.is_empty() {
        flags |= NAMES_THE_DOMAIN;
    }
    if !workstation.is_empty() {
        flags |= NAMES_THE_WORKSTATION;
    }
    let mut message = Message::new(1, 32);
    message.bytes.extend(flags.to_le_bytes());
    message.field(domain.as_bytes());
    message.field(workstation.as_bytes());
    message.finish()
}

fn answer(login: &NtlmLogin, challenge: &Challenge, moment: &Moment) -> Result<Vec<u8>, SendError> {
    let (user, domain) = user_and_domain(login);
    let mine: [u8; 8] = std::array::from_fn(|at| moment.random[at]);
    let time = file_time(moment.unix_millis);
    let answer = respond(login, challenge, mine, time)?;
    let mut message = Message::new(3, 64);
    message.field(&answer.lan_manager);
    message.field(&answer.nt);
    message.field(&wide(domain));
    message.field(&wide(user));
    message.field(&wide(&login.workstation));
    message.field(&[]);
    let flags = (USUAL_FLAGS | TARGET_INFO) & (challenge.flags | UNICODE | NTLM);
    message.bytes.extend(flags.to_le_bytes());
    Ok(message.finish())
}

pub(super) fn respond(
    login: &NtlmLogin,
    challenge: &Challenge,
    mine: [u8; 8],
    now: [u8; 8],
) -> Result<Answer, SendError> {
    let md5 = MessageDigest::md5();
    let key = owner_key(login)?;
    let time_of_the_server = challenge.time();
    let blob = [
        &[1, 1, 0, 0, 0, 0, 0, 0],
        time_of_the_server.unwrap_or(now).as_slice(),
        &mine,
        &[0; 4],
        &challenge.target_info,
        &[0; 4],
    ]
    .concat();
    let proof = hmac(md5, &key, &[challenge.nonce.as_slice(), &blob].concat())?;
    let lan_manager = if time_of_the_server.is_some() {
        vec![0; 24]
    } else {
        let proof = hmac(md5, &key, &[challenge.nonce, mine].concat())?;
        [proof.as_slice(), &mine].concat()
    };
    Ok(Answer {
        lan_manager,
        nt: [proof, blob].concat(),
    })
}

fn owner_key(login: &NtlmLogin) -> Result<Vec<u8>, SendError> {
    let (user, domain) = user_and_domain(login);
    let password = Md4::digest(wide(login.password.expose()));
    let owner = format!("{}{domain}", upper(user));
    hmac(MessageDigest::md5(), &password, &wide(&owner))
}

fn upper(text: &str) -> String {
    let one = |letter: char| {
        let mut letters = letter.to_uppercase();
        match (letters.next(), letters.next()) {
            (Some(upper), None) => upper,
            _ => letter,
        }
    };
    text.chars().map(one).collect()
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn file_time(unix_millis: i64) -> [u8; 8] {
    let millis = unix_millis.saturating_add(SECONDS_FROM_1601_TO_1970 * 1000);
    millis.saturating_mul(10_000).to_le_bytes()
}

struct Message {
    bytes: Vec<u8>,
    content: Vec<u8>,
    content_starts_at: usize,
}

impl Message {
    fn new(kind: u32, content_starts_at: usize) -> Self {
        Self {
            bytes: [SIGNATURE.as_slice(), &kind.to_le_bytes()].concat(),
            content: Vec::new(),
            content_starts_at,
        }
    }

    fn field(&mut self, value: &[u8]) {
        let size = u16::try_from(value.len()).unwrap_or(u16::MAX);
        let value = &value[..usize::from(size)];
        let start = u32::try_from(self.content_starts_at + self.content.len()).unwrap_or(u32::MAX);
        self.bytes.extend(size.to_le_bytes());
        self.bytes.extend(size.to_le_bytes());
        self.bytes.extend(start.to_le_bytes());
        self.content.extend(value);
    }

    fn finish(self) -> Vec<u8> {
        [self.bytes, self.content].concat()
    }
}
