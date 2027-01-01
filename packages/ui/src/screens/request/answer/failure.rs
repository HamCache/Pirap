use std::io::ErrorKind;
use std::path::Path;

use pirap_application::ports::{ScriptFault, ScriptMoment, SendError};
use pirap_application::{
    FileUse, Missing, ScriptProblem, SendProblem, StoppedByScript, WhyMissing, WhyStopped,
};
use pirap_domain::{DocPath, SecretSlot};
use pirap_text::{Msg, digits, duration};

use super::package_refusal::{Refused, in_short, of_a_package};
use crate::screens::request::model::Page;
use crate::screens::request::sections::Section;

pub(in crate::screens::request) enum About {
    Said(Msg),
    NotAllowed(Msg),
    Technical(String),
    Listed(Msg, Vec<Lack>),
    Package(Box<Refused>),
}

pub(in crate::screens::request) struct Lack {
    pub said: Msg,
    pub way: Way,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::screens::request) enum Way {
    Section(Section),
    ScriptLine { moment: ScriptMoment, line: u32 },
    Environment,
    ChooseFile(FileUse, std::path::PathBuf),
}

pub(in crate::screens::request) struct Failure {
    pub title: Msg,
    pub about: About,
    pub way: Option<Way>,
}

fn said(title: Msg, about: Msg, way: Option<Way>) -> Failure {
    Failure {
        title,
        about: About::Said(about),
        way,
    }
}

fn technical(title: Msg, reason: &str, way: Option<Way>) -> Failure {
    Failure {
        title,
        about: About::Technical(reason.to_owned()),
        way,
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

fn lack(missing: &Missing) -> Lack {
    match missing {
        Missing::Variable { name, why } => {
            let name = name.to_string();
            Lack {
                said: match why {
                    WhyMissing::NoValue => Msg::RequestMissingNoValue { name },
                    WhyMissing::NotOnThisComputer => Msg::RequestMissingNotHere { name },
                    WhyMissing::RefersToItself => Msg::RequestMissingLoop { name },
                },
                way: Way::Environment,
            }
        }
        Missing::PathVariable(name) => Lack {
            said: Msg::RequestMissingPath { name: name.clone() },
            way: Way::Section(Section::Params),
        },
        Missing::SecretField(slot) => {
            let of_the_settings = [
                SecretSlot::proxy_password(),
                SecretSlot::certificate_passphrase(),
                SecretSlot::pfx_passphrase(),
            ];
            let slot_name = slot.to_string();
            let name = slot_name.rsplit('/').next().unwrap_or_default();
            Lack {
                said: Msg::RequestMissingField {
                    name: name.to_owned(),
                },
                way: Way::Section(if of_the_settings.contains(slot) {
                    Section::Settings
                } else {
                    Section::Auth
                }),
            }
        }
    }
}

fn of_a_script(stopped: &StoppedByScript, own: &DocPath, is_in_the_lock: bool) -> Failure {
    let name = stopped.place.title.clone();
    let moment = stopped.place.moment;
    let line = match &stopped.why {
        WhyStopped::Failed(error) => error.line,
        WhyStopped::SkippedTheRequest => None,
    };
    let way = (stopped.place.document == *own).then_some(match line {
        Some(line) => Way::ScriptLine { moment, line },
        None => Way::Section(Section::Script),
    });
    match &stopped.why {
        WhyStopped::SkippedTheRequest => said(
            Msg::RequestFailScriptSkip { name },
            Msg::RequestFailScriptSkipAbout,
            way,
        ),
        WhyStopped::Failed(error) if error.fault == ScriptFault::VaultNotAllowed => Failure {
            title: Msg::RequestFailAgreed,
            about: About::NotAllowed(why_the_vault_stopped_it(stopped, error.line, own)),
            way,
        },
        WhyStopped::Failed(error) if matches!(error.fault, ScriptFault::Package(_)) => {
            let ScriptFault::Package(refusal) = &error.fault else {
                return technical(Msg::RequestFailNotSent, &error.fault.to_string(), way);
            };
            let (title, refused) = of_a_package(refusal, is_in_the_lock);
            Failure {
                title,
                way: way.filter(|_| refused.has_way),
                about: About::Package(Box::new(refused)),
            }
        }
        WhyStopped::Failed(error) => {
            let title = match error.line {
                Some(line) => Msg::RequestFailScriptLine {
                    name,
                    line: digits(line),
                },
                None => Msg::RequestFailScript { name },
            };
            technical(title, &error.fault.to_string(), way)
        }
    }
}

fn why_the_vault_stopped_it(stopped: &StoppedByScript, line: Option<u32>, own: &DocPath) -> Msg {
    let name = stopped.place.title.clone();
    match line {
        Some(line) if stopped.place.document == *own => {
            Msg::RequestVaultNotSent { line: digits(line) }
        }
        Some(line) => Msg::RequestVaultNotSentBy {
            name,
            line: digits(line),
        },
        None => Msg::RequestVaultNotSentAt { name },
    }
}

pub(in crate::screens::request) struct Problem {
    pub title: Msg,
    pub refusal: Option<Msg>,
}

impl Problem {
    pub fn of(problem: &ScriptProblem, own: Option<&DocPath>) -> Self {
        let name = problem.place.title.clone();
        let is_refused = problem.error.fault == ScriptFault::VaultNotAllowed;
        let is_own = own == Some(&problem.place.document);
        let title = match problem.error.line {
            Some(line) if is_refused && is_own => {
                Msg::RequestVaultStoppedAfter { line: digits(line) }
            }
            Some(line) => Msg::RequestFailScriptLine {
                name,
                line: digits(line),
            },
            None => Msg::RequestFailScript { name },
        };
        Self {
            title,
            refusal: match &problem.error.fault {
                ScriptFault::Package(refusal) => Some(in_short(refusal)),
                _ => is_refused.then_some(Msg::RequestVaultKept),
            },
        }
    }
}

fn leading_variable(url: &str) -> Option<&str> {
    let (name, _) = url.strip_prefix("{{")?.split_once("}}")?;
    Some(name.trim()).filter(|name| !name.is_empty())
}

fn refused(page: &Page) -> Msg {
    let named = leading_variable(&page.request.url).zip(page.around.environment.as_ref());
    match named {
        Some((name, environment)) => Msg::RequestFailRefusedNamedAbout {
            name: name.to_owned(),
            environment: environment.clone(),
        },
        None => Msg::RequestFailRefusedAbout,
    }
}

fn not_answered(error: &SendError, page: &Page) -> Failure {
    let settings = Some(Way::Section(Section::Settings));
    match error {
        SendError::Stopped => said(Msg::RequestStopped, Msg::RequestStoppedAbout, None),
        SendError::TimedOut(limit) => {
            let millis = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX);
            let time = duration(millis);
            said(
                Msg::RequestFailTime { time },
                Msg::RequestFailTimeAbout,
                settings,
            )
        }
        SendError::BadUrl(_) => said(Msg::RequestFailUrl, Msg::RequestFailUrlAbout, None),
        SendError::BadMethod(name) => said(
            Msg::RequestFailMethod { name: name.clone() },
            Msg::RequestFailMethodAbout,
            None,
        ),
        SendError::BadHeader(name) => said(
            Msg::RequestFailHeader { name: name.clone() },
            Msg::RequestFailHeaderAbout,
            None,
        ),
        SendError::HostNotFound(host) => said(
            Msg::RequestFailHost { host: host.clone() },
            Msg::RequestFailHostAbout,
            Some(Way::Environment),
        ),
        SendError::NotConnected { address, kind } => said(
            Msg::RequestFailConnect {
                host: address.clone(),
            },
            if *kind == ErrorKind::ConnectionRefused {
                refused(page)
            } else {
                Msg::RequestFailConnectAbout
            },
            Some(Way::Environment),
        ),
        SendError::ProxyRefused { proxy, reason } => {
            let reason = format!("{proxy}: {reason}");
            technical(Msg::RequestFailProxy, &reason, settings)
        }
        SendError::NotTrusted(reason) => said(
            Msg::RequestFailTrust,
            Msg::RequestFailTrustAbout {
                reason: reason.clone(),
            },
            settings,
        ),
        SendError::Tls(reason) => technical(Msg::RequestFailTls, reason, settings),
        SendError::BadCertificate(reason) => {
            technical(Msg::RequestFailCertificate, reason, settings)
        }
        SendError::BadCredentials(reason) => technical(
            Msg::RequestFailCredentials,
            reason,
            Some(Way::Section(Section::Auth)),
        ),
        SendError::TooManyRedirects(most) => said(
            Msg::RequestFailRedirects {
                count: digits(*most),
            },
            Msg::RequestFailRedirectsAbout,
            settings,
        ),
        SendError::PrivatePayloadKept { host } => said(
            Msg::RequestFailPrivateBody { host: host.clone() },
            Msg::RequestFailPrivateBodyAbout,
            settings,
        ),
        SendError::BadAnswer(reason) => technical(Msg::RequestFailAnswer, reason, None),
        SendError::ConnectionLost => said(Msg::RequestFailLost, Msg::RequestStoppedAbout, None),
        SendError::Unreadable { path, .. } => said(
            Msg::RequestFailFile {
                name: file_name(path),
            },
            Msg::RequestFailFileAbout,
            Some(Way::Section(Section::Body)),
        ),
    }
}

impl Failure {
    pub fn of(problem: &SendProblem, page: &Page) -> Self {
        let own = &page.item.path;
        let settings = Some(Way::Section(Section::Settings));
        let auth = Some(Way::Section(Section::Auth));
        match problem {
            SendProblem::Session(error) => {
                technical(Msg::RequestFailNotSent, &error.to_string(), None)
            }
            SendProblem::NotARequest(_) => {
                technical(Msg::RequestFailNotSent, &problem.to_string(), None)
            }
            SendProblem::Missing(missing) => Self {
                title: Msg::RequestFailMissing {
                    count: digits(missing.len() as u64),
                },
                about: About::Listed(
                    Msg::RequestFailMissingAbout,
                    missing.iter().map(lack).collect(),
                ),
                way: None,
            },
            SendProblem::BadUrl(_) => said(Msg::RequestFailUrl, Msg::RequestFailUrlAbout, None),
            SendProblem::BadProxy => said(
                Msg::RequestFailProxyAddress,
                Msg::RequestFailProxyAddressAbout,
                settings,
            ),
            SendProblem::BadAuth(error) => {
                technical(Msg::RequestFailCredentials, &error.to_string(), auth)
            }
            SendProblem::ValuesGrowTooLarge => {
                said(Msg::RequestFailLarge, Msg::RequestFailLargeAbout, None)
            }
            SendProblem::BadGraphQlVariables => said(
                Msg::RequestFailGraphql,
                Msg::RequestFailNotSent,
                Some(Way::Section(Section::Body)),
            ),
            SendProblem::FileNotChosen(purpose, path) => said(
                Msg::RequestFailUnchosen {
                    name: file_name(path),
                },
                Msg::RequestFailUnchosenAbout,
                Some(Way::ChooseFile(*purpose, path.clone())),
            ),
            SendProblem::NoCertificateFiles { host, .. } => said(
                Msg::RequestFailNoCertificate { host: host.clone() },
                Msg::RequestFailNoCertificateAbout,
                None,
            ),
            SendProblem::ExternalFile(error) => {
                technical(Msg::RequestFailNotSent, &error.to_string(), None)
            }
            SendProblem::Login(_) => said(Msg::RequestFailLogin, Msg::RequestFailLoginAbout, auth),
            SendProblem::NotAgreed(deliveries) => {
                let hosts: std::collections::BTreeSet<&str> =
                    deliveries.iter().map(|one| one.to.host.as_str()).collect();
                let host = hosts.into_iter().collect::<Vec<_>>().join(", ");
                said(
                    Msg::RequestFailAgreed,
                    Msg::RequestFailAgreedAbout { host },
                    None,
                )
            }
            SendProblem::AnswersTooLarge(_) => {
                technical(Msg::RequestFailScriptAnswers, &problem.to_string(), None)
            }
            SendProblem::ScriptStopped(stopped) => of_a_script(stopped, own, page.is_in_the_lock),
            SendProblem::NotAnswered { error, .. } => not_answered(error, page),
        }
    }
}
