use serde::Serialize;

use crate::address::{Address, name_in_its_script};
use crate::doc_path::DocPath;
use crate::hash::ContentHash;
use crate::secret::SecretSlot;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Carried {
    Secret {
        document: DocPath,
        slot: SecretSlot,
    },
    Certificate {
        document: DocPath,
        file: String,
        #[serde(skip)]
        written: String,
    },
    Attached {
        document: DocPath,
        file: String,
        #[serde(skip)]
        written: String,
    },
    Script {
        document: DocPath,
    },
    Cookies,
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

    pub fn host_in_its_script(&self) -> Option<String> {
        name_in_its_script(&self.host)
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
                    written: "variables/token".to_owned(),
                },
                ..first.clone()
            },
            Delivery {
                what: Carried::Attached {
                    document: dev.parse().unwrap(),
                    file: "variables/token".to_owned(),
                    written: "variables/token".to_owned(),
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
                what: Carried::Cookies,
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

    #[test]
    fn a_yes_that_was_kept_before_stays_known() {
        let dev: DocPath = "environments/dev.yaml".parse().unwrap();
        let orders: DocPath = "collections/orders/collection.yaml".parse().unwrap();
        let to = |through: Through| {
            Destination::new(&Address::of("https://a.test/x").unwrap(), true, through)
        };
        let kept = |what: Carried, to: Destination| {
            let environment = Some(dev.clone());
            let delivery = Delivery {
                environment,
                what,
                to,
            };
            delivery.key().to_string()
        };
        let proxy = Through::Proxy {
            server: "http://p:1".to_owned(),
            bypass: vec!["b.test".to_owned()],
        };
        let keys = [
            kept(
                Carried::Secret {
                    document: dev.clone(),
                    slot: SecretSlot::parse("variables/token").unwrap(),
                },
                to(Through::NoProxy),
            ),
            kept(
                Carried::Certificate {
                    document: orders.clone(),
                    file: "client.pem".to_owned(),
                    written: "a link to it".to_owned(),
                },
                to(Through::TheProxyOfThisComputer),
            ),
            kept(
                Carried::Attached {
                    document: orders.clone(),
                    file: "photo.png".to_owned(),
                    written: "a link to it".to_owned(),
                },
                to(proxy),
            ),
            kept(
                Carried::Script { document: orders },
                to(Through::NoProxy).that_sends_auth_on(true),
            ),
        ];
        let known = [
            "055f00f3cf8b893ce841eefe0200d9adcf43ee3912b12e000a4c277d149a5f40",
            "8d3672e3dfa59e0041a770e790be6f0b5b158658983ed6f3499bd6b402b159f5",
            "8a57ed0685edfba0e2158437cbe419b67823bddc5e98becaff082ef2bd70d38e",
            "40bc924ce20ff77d2f1243355a43b6690a2dc4b79fea46037c36efe7054ac166",
        ];
        assert_eq!(keys, known);
    }
}
