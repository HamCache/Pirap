use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use openssl::x509::X509;
use security_framework::trust_settings::{Domain, TrustSettings, TrustSettingsForCertificate};

use crate::proxy::SystemProxies;

const ROOTS_STAY: Duration = Duration::from_secs(300);
const PROXIES_STAY: Duration = Duration::from_secs(2);

pub trait System: Send + Sync {
    fn roots(&self) -> Vec<X509>;

    fn proxies(&self) -> SystemProxies;
}

type Remembered<T> = Mutex<Option<(Instant, T)>>;

#[derive(Default)]
pub struct Mac {
    roots: Remembered<Vec<X509>>,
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
    fn roots(&self) -> Vec<X509> {
        remember(&self.roots, ROOTS_STAY, trusted_roots)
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

fn trusted_roots() -> Vec<X509> {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let mut roots = Vec::new();
    for domain in [Domain::User, Domain::Admin, Domain::System] {
        let settings = TrustSettings::new(domain);
        let Ok(certificates) = settings.iter() else {
            continue;
        };
        for certificate in certificates {
            let der = certificate.to_der();
            if seen.contains(&der) {
                continue;
            }
            let trust = settings
                .tls_trust_settings_for_certificate(&certificate)
                .map(|trust| trust.unwrap_or(TrustSettingsForCertificate::TrustRoot));
            let is_trusted = match trust {
                Ok(
                    TrustSettingsForCertificate::TrustRoot
                    | TrustSettingsForCertificate::TrustAsRoot,
                ) => true,
                Ok(TrustSettingsForCertificate::Unspecified) => continue,
                Ok(TrustSettingsForCertificate::Deny | TrustSettingsForCertificate::Invalid)
                | Err(_) => false,
            };
            if is_trusted {
                roots.extend(X509::from_der(&der));
            }
            seen.push(der);
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_gives_its_roots() {
        assert!(trusted_roots().len() > 50);
    }
}
