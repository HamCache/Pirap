use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use openssl::x509::X509;
use security_framework::certificate::SecCertificate;
use security_framework::policy::SecPolicy;
use security_framework::secure_transport::SslProtocolSide;
use security_framework::trust::SecTrust;

use crate::proxy::SystemProxies;

const PROXIES_STAY: Duration = Duration::from_secs(2);

pub trait System: Send + Sync {
    fn trusts(&self, chain: &[X509], host: &str) -> Result<(), String>;

    fn proxies(&self) -> SystemProxies;
}

type Remembered<T> = Mutex<Option<(Instant, T)>>;

#[derive(Default)]
pub struct Mac {
    proxies: Remembered<SystemProxies>,
}

fn remember<T: Clone>(place: &Remembered<T>, stays: Duration, ask: impl FnOnce() -> T) -> T {
    let mut place = place.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((since, known)) = &*place
        && since.elapsed() < stays
    {
        return known.clone();
    }
    let fresh = ask();
    *place = Some((Instant::now(), fresh.clone()));
    fresh
}

impl System for Mac {
    fn trusts(&self, chain: &[X509], host: &str) -> Result<(), String> {
        check_like_macos(chain, host, None)
    }

    fn proxies(&self) -> SystemProxies {
        remember(&self.proxies, PROXIES_STAY, || {
            Command::new("/usr/sbin/scutil")
                .arg("--proxy")
                .output()
                .map(|output| SystemProxies::from_scutil(&String::from_utf8_lossy(&output.stdout)))
                .unwrap_or_default()
        })
    }
}

const MEANINGS: [(isize, &str); 9] = [
    (-67_602, "it belongs to another name"),
    (-67_609, "it is not meant for a server"),
    (-67_654, "the trust settings of macOS deny it"),
    (-67_818, "it has expired"),
    (-67_819, "it is not valid yet"),
    (-67_820, "its issuer took it back"),
    (-67_843, "nobody that macOS trusts stands behind it"),
    (-67_901, "it is valid for longer than macOS allows"),
    (-25_318, "its chain is not complete"),
];

fn meaning_of(code: isize) -> String {
    MEANINGS
        .iter()
        .find(|(known, _)| *known == code)
        .map_or_else(
            || format!("macOS refuses it with error {code}"),
            |(_, meaning)| (*meaning).to_owned(),
        )
}

pub fn check_like_macos(
    chain: &[X509],
    host: &str,
    only_these_roots: Option<&[X509]>,
) -> Result<(), String> {
    let unreadable = |_| "macOS cannot read it".to_owned();
    let for_macos = |certificates: &[X509]| {
        certificates
            .iter()
            .map(|certificate| {
                let der = certificate.to_der().map_err(|_| unreadable(()))?;
                SecCertificate::from_der(&der).map_err(|_| unreadable(()))
            })
            .collect::<Result<Vec<_>, String>>()
    };
    let failed = |error: security_framework::base::Error| meaning_of(error.code() as isize);
    let policy = SecPolicy::create_ssl(SslProtocolSide::SERVER, Some(host));
    let mut trust =
        SecTrust::create_with_certificates(&for_macos(chain)?, &[policy]).map_err(failed)?;
    trust.set_network_fetch_allowed(false).map_err(failed)?;
    if let Some(roots) = only_these_roots {
        trust
            .set_anchor_certificates(&for_macos(roots)?)
            .map_err(failed)?;
        trust
            .set_trust_anchor_certificates_only(true)
            .map_err(failed)?;
    }
    trust
        .evaluate_with_error()
        .map_err(|error| meaning_of(error.code()))
}

#[cfg(test)]
mod tests {
    use security_framework::trust_settings::{Domain, TrustSettings};

    use super::*;

    #[test]
    fn a_root_of_macos_is_known_only_while_macos_is_asked() {
        let nobody = meaning_of(-67_843);
        let roots = TrustSettings::new(Domain::System).iter().unwrap();
        let unknown_alone = roots
            .map(|root| [X509::from_der(&root.to_der()).unwrap()])
            .filter(|root| check_like_macos(root, "a.test", Some(&[])) == Err(nobody.clone()))
            .collect::<Vec<_>>();
        assert!(unknown_alone.len() > 50);
        for root in unknown_alone {
            let verdict = check_like_macos(&root, "a.test", None);
            assert!(verdict.is_err() && verdict != Err(nobody.clone()));
        }
    }
}
