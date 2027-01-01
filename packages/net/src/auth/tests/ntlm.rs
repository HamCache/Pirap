use pirap_domain::request::NtlmLogin;

use super::support::ntlm::{Account, Said, Server};
use super::*;
use crate::auth::ntlm::{Challenge, respond};

const SERVER: Server = Server {
    nonce: [1, 2, 3, 4, 5, 6, 7, 8],
    target: "Shop",
    time: Some(0x01d9_0000_1234_5678),
};

fn login(username: &str, domain: &str) -> NtlmLogin {
    NtlmLogin {
        username: username.to_owned(),
        password: secret("Password"),
        never_retries: false,
        domain: domain.to_owned(),
        workstation: "Computer".to_owned(),
    }
}

fn bytes(hex: &str) -> Vec<u8> {
    let digits: String = hex.split_whitespace().collect();
    (0..digits.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).unwrap())
        .collect()
}

fn asks() -> (String, String) {
    ("WWW-Authenticate".to_owned(), "Negotiate, NTLM".to_owned())
}

#[test]
fn the_answer_matches_ms_nlmp_4_2_4() {
    let challenge = bytes(
        "4e544c4d53535000 02000000 0c000c00 38000000 33828ae2 0123456789abcdef
         0000000000000000 24002400 44000000 0600701700 00000f 530065007200760065007200
         02000c00 44006f006d00610069006e00 01000c00 530065007200760065007200 00000000",
    );
    let challenge = Challenge::read(&challenge).unwrap();
    let answer = respond(&login("User", "Domain"), &challenge, [0xaa; 8], [0; 8]).unwrap();
    assert_eq!(
        answer.lan_manager,
        bytes("86c35097ac9cec102554764a57cccc19 aaaaaaaaaaaaaaaa")
    );
    assert_eq!(
        answer.nt,
        bytes(
            "68cd0ab851e51c96aabc927bebef6a1c 0101000000000000 0000000000000000 aaaaaaaaaaaaaaaa
             00000000 02000c00 44006f006d00610069006e00 01000c00 530065007200760065007200
             00000000 00000000"
        )
    );
}

#[test]
fn three_messages_sign_in_on_one_connection() {
    let body = Memory::text("text/plain", "hello");
    for time in [SERVER.time, None] {
        let server = Server { time, ..SERVER };
        for (typed, domain) in [
            (login("Ångström", "Shop"), "Shop"),
            (login("Shop\\Ångström", ""), "Shop"),
            (login("CORP\\Ångström", "Shop"), "Shop"),
            (login("Ångström", ""), ""),
        ] {
            let mut request = request("POST", "http://api.test/a", &[], &body);
            let mut signer = Signer::new(Credentials::Ntlm(typed));
            let mut hear = |signer: &mut Signer| {
                signer.sign(&mut request, &NOON).unwrap();
                on_the_wire(&request, &body)
            };
            let first = hear(&mut signer);
            assert_eq!(server.listen(&first), Ok(Said::Nothing));
            assert_eq!(
                unauthorized(&mut signer, &asks()),
                Next::SendAgain {
                    on_the_same_connection: false
                }
            );
            let offer = hear(&mut signer);
            assert_eq!(
                server.listen(&offer),
                Ok(Said::Offer {
                    domain: domain.to_uppercase(),
                    workstation: "COMPUTER".to_owned()
                })
            );
            assert_eq!(
                unauthorized(&mut signer, &server.challenge()),
                Next::SendAgain {
                    on_the_same_connection: true
                }
            );
            let answer = hear(&mut signer);
            let account = Account {
                user: "Ångström",
                domain,
                workstation: "Computer",
                password: "Password",
            };
            assert_eq!(server.check(&answer, account), Ok(()));
            let wrong = Account {
                password: "password",
                ..account
            };
            assert!(server.check(&answer, wrong).is_err());
            let other = Server {
                nonce: [9; 8],
                ..server
            };
            assert!(other.check(&answer, account).is_err());

            assert_eq!(signer.answer(302, &[]), Ok(Next::Done));
            let next = hear(&mut signer);
            assert_eq!(server.listen(&next), Ok(Said::Nothing));
            assert_ne!(unauthorized(&mut signer, &asks()), Next::Done);
        }
    }
}

#[test]
fn a_refused_login_ends() {
    let body = Memory::default();
    let mut request = request("GET", "http://api.test/a", &[], &body);
    let mut signer = Signer::new(Credentials::Ntlm(login("User", "")));
    assert_ne!(unauthorized(&mut signer, &asks()), Next::Done);
    signer.sign(&mut request, &NOON).unwrap();
    assert_ne!(unauthorized(&mut signer, &SERVER.challenge()), Next::Done);
    signer.sign(&mut request, &NOON).unwrap();
    assert_eq!(unauthorized(&mut signer, &asks()), Next::Done);

    assert_ne!(unauthorized(&mut signer, &asks()), Next::Done);
    assert_eq!(unauthorized(&mut signer, &asks()), Next::Done);

    let basic = ("WWW-Authenticate".to_owned(), "Basic realm=x".to_owned());
    assert_eq!(unauthorized(&mut signer, &basic), Next::Done);
    let mut quiet = Signer::new(Credentials::Ntlm(NtlmLogin {
        never_retries: true,
        ..login("User", "")
    }));
    assert_eq!(unauthorized(&mut quiet, &asks()), Next::Done);
}

#[test]
fn a_broken_challenge_is_an_error_and_never_a_panic() {
    let whole = SERVER.challenge().1;
    let whole = crate::auth::encoding::from_base64(whole.split_once(' ').unwrap().1).unwrap();
    for size in 0..whole.len() {
        assert_eq!(Challenge::read(&whole[..size]), None, "{size}");
    }
    let mut signer = Signer::new(Credentials::Ntlm(login("User", "")));
    unauthorized(&mut signer, &asks());
    let broken = ("WWW-Authenticate".to_owned(), "NTLM AAAA".to_owned());
    assert!(matches!(
        signer.answer(401, &[broken]),
        Err(SendError::BadAnswer(_))
    ));

    for at in 48..whole.len() {
        for byte in [0, 0xff] {
            let mut changed = whole.clone();
            changed[at] = byte;
            if let Some(challenge) = Challenge::read(&changed) {
                respond(&login("User", ""), &challenge, [0; 8], [0; 8]).unwrap();
            }
        }
    }
}
