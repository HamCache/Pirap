use md4::{Digest, Md4};
use openssl::hash::MessageDigest;

use super::{Received, Verdict, base64_bytes, keyed, same, to_base64};

const UNICODE: u32 = 1;
const EXTENDED_SECURITY: u32 = 1 << 19;

pub struct Server {
    pub nonce: [u8; 8],
    pub target: &'static str,
    pub time: Option<u64>,
}

#[derive(Clone, Copy)]
pub struct Account<'a> {
    pub user: &'a str,
    pub domain: &'a str,
    pub workstation: &'a str,
    pub password: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Said {
    Nothing,
    Offer { domain: String, workstation: String },
    Answer,
}

impl Server {
    pub fn challenge(&self) -> (String, String) {
        let target = utf16(self.target);
        let info = self.target_info();
        let mut message = b"NTLMSSP\0\x02\0\0\0".to_vec();
        push_place(&mut message, target.len(), 48);
        message
            .extend((UNICODE | 4 | 0x200 | 0x8000 | EXTENDED_SECURITY | 0x80_0000).to_le_bytes());
        message.extend(self.nonce);
        message.extend([0; 8]);
        push_place(&mut message, info.len(), 48 + target.len());
        message.extend(target);
        message.extend(info);
        (
            "WWW-Authenticate".to_owned(),
            format!("NTLM {}", to_base64(&message)),
        )
    }

    fn target_info(&self) -> Vec<u8> {
        let mut info = Vec::new();
        let mut add = |kind: u16, value: &[u8]| {
            info.extend(kind.to_le_bytes());
            info.extend((value.len() as u16).to_le_bytes());
            info.extend(value);
        };
        add(2, &utf16(self.target));
        add(1, &utf16("SERVER"));
        if let Some(time) = self.time {
            add(7, &time.to_le_bytes());
        }
        add(0, &[]);
        info
    }

    pub fn listen(&self, received: &Received) -> Result<Said, String> {
        if received.header("authorization").is_none() {
            return Ok(Said::Nothing);
        }
        let message = base64_bytes(received.login("NTLM")?)?;
        if !message.starts_with(b"NTLMSSP\0") {
            return Err("not an NTLM message".to_owned());
        }
        match number(&message, 8)? {
            1 => {
                let flags = number(&message, 12)?;
                if flags & UNICODE == 0 || flags & EXTENDED_SECURITY == 0 {
                    return Err(format!("the flags are {flags:#x}"));
                }
                let text =
                    |at| Ok::<_, String>(String::from_utf8_lossy(part(&message, at)?).into_owned());
                let (domain, workstation) = (text(16)?, text(24)?);
                let is_said = |text: &String, flag: u32| text.is_empty() == (flags & flag == 0);
                if !is_said(&domain, 0x1000) || !is_said(&workstation, 0x2000) {
                    return Err("the flags and the names disagree".to_owned());
                }
                Ok(Said::Offer {
                    domain,
                    workstation,
                })
            }
            3 => Ok(Said::Answer),
            other => Err(format!("message {other}")),
        }
    }

    pub fn check(&self, received: &Received, account: Account<'_>) -> Verdict {
        if self.listen(received)? != Said::Answer {
            return Err("not the last message".to_owned());
        }
        let message = base64_bytes(received.login("NTLM")?)?;
        let name = |at| {
            let units: Vec<u16> = part(&message, at)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            Ok::<_, String>(String::from_utf16_lossy(&units))
        };
        same("domain", &name(28)?, account.domain)?;
        same("user", &name(36)?, account.user)?;
        same("workstation", &name(44)?, account.workstation)?;

        let md5 = MessageDigest::md5();
        let password = Md4::digest(utf16(account.password));
        let owner = [account.user.to_uppercase().as_str(), account.domain].concat();
        let key = keyed(md5, &password, &utf16(&owner))?;
        let nt = part(&message, 20)?;
        let (proof, blob) = nt.split_at_checked(16).ok_or("a short answer")?;
        let right = keyed(md5, &key, &[&self.nonce, blob].concat())?;
        if proof != right {
            return Err("the proof is wrong".to_owned());
        }
        let info = blob.get(28..blob.len() - 4).ok_or("a short blob")?;
        if !blob.starts_with(&[1, 1]) || info != self.target_info() {
            return Err("the target information changed".to_owned());
        }
        let lan_manager = part(&message, 12)?;
        let right = match self.time {
            Some(time) if blob[8..16] != time.to_le_bytes() => {
                return Err("not the time of the server".to_owned());
            }
            Some(_) => vec![0; 24],
            None => {
                let mine = &blob[16..24];
                [
                    keyed(md5, &key, &[&self.nonce, mine].concat())?,
                    mine.to_vec(),
                ]
                .concat()
            }
        };
        (lan_manager == right)
            .then_some(())
            .ok_or_else(|| "the LM answer is wrong".to_owned())
    }
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect()
}

fn push_place(message: &mut Vec<u8>, size: usize, start: usize) {
    message.extend((size as u16).to_le_bytes());
    message.extend((size as u16).to_le_bytes());
    message.extend((start as u32).to_le_bytes());
}

fn number(message: &[u8], at: usize) -> Result<u32, String> {
    let bytes = message.get(at..at + 4).ok_or("a short message")?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn part(message: &[u8], at: usize) -> Result<&[u8], String> {
    let size = (number(message, at)? & 0xffff) as usize;
    let start = number(message, at + 4)? as usize;
    message
        .get(start..start + size)
        .ok_or_else(|| format!("the field at {at} points outside"))
}
