use serde::Serialize;

use crate::address::Address;
use crate::doc_path::DocPath;
use crate::hash::ContentHash;
use crate::secret::SecretSlot;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Carried {
    Secret { document: DocPath, slot: SecretSlot },
    Certificate { document: DocPath, file: String },
    Attached { document: DocPath, file: String },
    Script { document: DocPath },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Through {
    TheProxyOfThisComputer,
    NoProxy,
    Proxy { server: String, bypass: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Destination {
    pub host: String,
    pub port: u16,
    pub is_tls: bool,
    pub is_certificate_checked: bool,
    pub through: Through,
    pub sends_auth_to_other_hosts: bool,
}

impl Destination {
    pub fn new(address: &Address, verifies_tls: bool, through: Through) -> Self {
        Self {
            host: address.host.clone(),
            port: address.port,
            is_tls: address.is_tls,
            is_certificate_checked: address.is_tls && verifies_tls,
            through,
            sends_auth_to_other_hosts: false,
        }
    }

    pub fn that_sends_auth_on(self, sends_auth_to_other_hosts: bool) -> Self {
        Self {
            sends_auth_to_other_hosts,
            ..self
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Delivery {
    pub environment: Option<DocPath>,
    pub what: Carried,
    pub to: Destination,
}

impl Delivery {
    pub fn key(&self) -> ContentHash {
        let text = serde_json::to_vec(self).expect("a delivery has text keys and plain values");
        ContentHash::of(&text)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn whatever_lets_another_reader_in_makes_another_key() {
        let secret = |slot: &str, document: &str| Carried::Secret {
            document: document.parse().unwrap(),
            slot: SecretSlot::parse(slot).unwrap(),
        };
        let to = |url: &str, verifies_tls: bool, through: Through| {
            Destination::new(&Address::of(url).unwrap(), verifies_tls, through)
        };
        let dev = "environments/dev.yaml";
        let proxy = |server: &str, bypass: &[&str]| Through::Proxy {
            server: server.to_owned(),
            bypass: bypass.iter().map(|text| (*text).to_owned()).collect(),
        };
        let first = Delivery {
            environment: Some(dev.parse().unwrap()),
            what: secret("variables/token", dev),
            to: to("https://a.test/x", true, Through::NoProxy),
        };
        let mut others = vec![
            Delivery {
                environment: None,
                ..first.clone()
            },
            Delivery {
                what: secret("variables/token", "globals.yaml"),
                ..first.clone()
            },
            Delivery {
                what: secret("auth/token", dev),
                ..first.clone()
            },
            Delivery {
                what: Carried::Certificate {
                    document: dev.parse().unwrap(),
                    file: "variables/token".to_owned(),
                },
                ..first.clone()
            },
            Delivery {
                what: Carried::Attached {
                    document: dev.parse().unwrap(),
                    file: "variables/token".to_owned(),
                },
                ..first.clone()
            },
            Delivery {
                what: Carried::Script {
                    document: dev.parse().unwrap(),
                },
                ..first.clone()
            },
            Delivery {
                to: first.to.clone().that_sends_auth_on(true),
                ..first.clone()
            },
        ];
        others.extend(
            [
                to("https://b.test", true, Through::NoProxy),
                to("https://a.test:444", true, Through::NoProxy),
                to("http://a.test:443", true, Through::NoProxy),
                to("https://a.test", false, Through::NoProxy),
                to("https://a.test", true, Through::TheProxyOfThisComputer),
                to("https://a.test", true, proxy("http://p", &[])),
                to("https://a.test", true, proxy("http://p", &["a.test"])),
                to("https://a.test", true, proxy("http://q", &[])),
            ]
            .map(|to| Delivery {
                to,
                ..first.clone()
            }),
        );
        let keys: BTreeSet<_> = others.iter().chain([&first]).map(Delivery::key).collect();
        assert_eq!(keys.len(), others.len() + 1);
        let same = Delivery {
            to: to("https://A.test:443/other?q", true, Through::NoProxy),
            ..first.clone()
        };
        assert_eq!(same.key(), first.key());
    }
}
