use pirap_application::ports::{PackageRefusal, UnpackError, WhyNoPackage};
use pirap_domain::{PackageChecksum, PackageId, RegistryError, WrongPackage};
use pirap_text::{Msg, megabytes};

const SHOWN_FIRST: usize = 6;
const SHOWN_LAST: usize = 4;

#[derive(Default)]
pub(in crate::screens::request) struct Refused {
    pub paragraphs: Vec<Msg>,
    pub facts: Vec<Fact>,
    pub space: Option<Space>,
    pub reason: Option<String>,
    pub then: Option<Msg>,
    pub again: Option<Msg>,
    pub has_way: bool,
    pub opens_the_lock: bool,
}

pub(in crate::screens::request) struct Fact {
    pub label: Msg,
    pub value: String,
    pub is_wrong: bool,
}

#[derive(Clone, Copy)]
pub(in crate::screens::request) struct Space {
    pub bytes: u64,
    pub most: u64,
}

fn named(id: &PackageId) -> (String, String) {
    (id.name.as_str().to_owned(), id.version.to_string())
}

fn without_registry(typed: &str) -> &str {
    let typed = typed
        .strip_prefix("npm:")
        .or_else(|| typed.strip_prefix("jsr:"))
        .unwrap_or(typed);
    match typed.rfind('@') {
        Some(at) if at > 0 => &typed[..at],
        _ => typed,
    }
}

fn short(checksum: &PackageChecksum) -> String {
    let whole = checksum.to_string();
    let (kind, digest) = whole.split_once('-').unwrap_or(("", &whole));
    let digest: Vec<char> = digest.trim_end_matches('=').chars().collect();
    let first: String = digest.iter().take(SHOWN_FIRST).collect();
    let last = digest.len().saturating_sub(SHOWN_LAST);
    let last: String = digest[last..].iter().collect();
    format!("{kind}-{first}…{last}")
}

fn fact(label: Msg, value: impl Into<String>) -> Fact {
    Fact {
        label,
        value: value.into(),
        is_wrong: false,
    }
}

fn simple(title: Msg, about: Msg) -> (Msg, Refused) {
    let refused = Refused {
        paragraphs: vec![about],
        has_way: true,
        ..Refused::default()
    };
    (title, refused)
}

fn of_the_name(wrong: &WrongPackage) -> (Msg, Refused) {
    match wrong {
        WrongPackage::NoExactVersion { typed, example } => {
            let name = without_registry(typed).to_owned();
            let (title, refused) = simple(
                Msg::RequestPackageNoVersion { name },
                Msg::RequestPackageNoVersionAbout,
            );
            let facts = vec![
                fact(Msg::RequestPackageNow, typed),
                fact(Msg::RequestPackageExample, example),
            ];
            let then = Some(Msg::RequestPackageNothing);
            (
                title,
                Refused {
                    facts,
                    then,
                    ..refused
                },
            )
        }
        WrongPackage::OfATeam(name) => {
            let (title, refused) = simple(
                Msg::RequestPackageTeam { name: name.clone() },
                Msg::RequestPackageTeamAbout,
            );
            let then = Some(Msg::RequestPackageTeamThen);
            (title, Refused { then, ..refused })
        }
        WrongPackage::NotAPackage(typed) => {
            let (title, refused) = simple(
                Msg::RequestPackageNotAName,
                Msg::RequestPackageNotANameAbout,
            );
            let facts = vec![fact(Msg::RequestPackageNow, typed)];
            let then = Some(Msg::RequestPackageNothing);
            (
                title,
                Refused {
                    facts,
                    then,
                    ..refused
                },
            )
        }
    }
}

fn differs(
    package: &PackageId,
    saved: &PackageChecksum,
    received: &PackageChecksum,
    is_in_the_lock: bool,
) -> (Msg, Refused) {
    let (name, version) = named(package);
    let (about, label, then) = if is_in_the_lock {
        (
            Msg::RequestPackageDiffersAbout,
            Msg::RequestPackageSaved,
            Msg::RequestPackageDiffersThen,
        )
    } else {
        (
            Msg::RequestPackagePromisedAbout,
            Msg::RequestPackagePromised,
            Msg::RequestPackagePromisedThen,
        )
    };
    let refused = Refused {
        paragraphs: vec![about],
        facts: vec![
            fact(label, short(saved)),
            Fact {
                is_wrong: true,
                ..fact(Msg::RequestPackageReceived, short(received))
            },
        ],
        then: Some(then),
        again: Some(Msg::RequestPackageTryAgain),
        has_way: !is_in_the_lock,
        opens_the_lock: is_in_the_lock,
        ..Refused::default()
    };
    (Msg::RequestPackageDiffers { name, version }, refused)
}

fn too_large(package: &PackageId, size: Option<u64>, present: u64, most: u64) -> (Msg, Refused) {
    let (name, version) = named(package);
    let limit = Msg::RequestPackageLimit {
        most: megabytes(most),
    };
    let (second, space, then) = match size {
        Some(size) => (
            Msg::RequestPackageInUse {
                present: megabytes(present),
                size: megabytes(size),
            },
            Some(Space {
                bytes: present.saturating_add(size),
                most,
            }),
            Msg::RequestPackageTooLargeThen,
        ),
        None => (
            Msg::RequestPackageStoppedUnpacking,
            None,
            Msg::RequestPackageTooLargeUnpacked,
        ),
    };
    let refused = Refused {
        paragraphs: vec![limit, second],
        space,
        then: Some(then),
        has_way: true,
        opens_the_lock: true,
        ..Refused::default()
    };
    (Msg::RequestPackageTooLarge { name, version }, refused)
}

fn unusable(package: &PackageId, about: Msg) -> (Msg, Refused) {
    let (name, version) = named(package);
    let (title, refused) = simple(Msg::RequestPackageUnusable { name, version }, about);
    let then = Some(Msg::RequestPackageUnusableThen);
    (title, Refused { then, ..refused })
}

fn not_planned(error: &RegistryError) -> (Msg, Refused) {
    match error {
        RegistryError::NoSuchVersion { name, wanted } => simple(
            Msg::RequestPackageNoSuchVersion {
                name: name.as_str().to_owned(),
                version: wanted.to_string(),
            },
            Msg::RequestPackageNothing,
        ),
        RegistryError::NeedsANativePart(id) => unusable(id, Msg::RequestPackageNative),
        error => {
            let (title, refused) = simple(Msg::RequestPackageFailed, Msg::RequestPackageNothing);
            let reason = Some(error.to_string());
            (title, Refused { reason, ..refused })
        }
    }
}

fn no_answer(name: &str, why: &WhyNoPackage) -> (Msg, Refused) {
    let (title, refused) = simple(
        Msg::RequestPackageNoAnswer,
        Msg::RequestPackageNoAnswerAbout {
            name: name.to_owned(),
        },
    );
    let (then, reason) = match why {
        WhyNoPackage::Status(status) => (
            Some(Msg::RequestPackageStatus {
                status: status.to_string(),
            }),
            None,
        ),
        WhyNoPackage::LongerThan(most) => (
            Some(Msg::RequestPackageLonger {
                most: megabytes(*most),
            }),
            None,
        ),
        WhyNoPackage::NotSent(error) => (None, Some(error.to_string())),
    };
    let again = Some(Msg::RequestPackageTryAgain);
    (
        title,
        Refused {
            then,
            reason,
            again,
            ..refused
        },
    )
}

pub(in crate::screens::request) fn of_a_package(
    refusal: &PackageRefusal,
    is_in_the_lock: bool,
) -> (Msg, Refused) {
    match refusal {
        PackageRefusal::Declined(id) => {
            let (name, version) = named(id);
            let (title, refused) = simple(
                Msg::RequestFailAgreed,
                Msg::RequestPackageDeclined { name, version },
            );
            let then = Some(Msg::RequestPackageDeclinedThen);
            let again = Some(Msg::RequestSendAgain);
            (
                title,
                Refused {
                    then,
                    again,
                    ..refused
                },
            )
        }
        PackageRefusal::OnlyTheUser(id) => {
            let (name, version) = named(id);
            simple(
                Msg::RequestFailAgreed,
                Msg::RequestPackageOnlyYou { name, version },
            )
        }
        PackageRefusal::ChecksumDiffers {
            package,
            saved,
            received,
        } => differs(package, saved, received, is_in_the_lock),
        PackageRefusal::TooLarge {
            package,
            size,
            present,
            most,
        } => too_large(package, *size, *present, *most),
        PackageRefusal::Wrong(wrong) => of_the_name(wrong),
        PackageRefusal::NotFound(name) => {
            let (title, refused) = simple(
                Msg::RequestPackageNotFound {
                    name: name.as_str().to_owned(),
                },
                Msg::RequestPackageNotFoundAbout,
            );
            let then = Some(Msg::RequestPackageNothing);
            (title, Refused { then, ..refused })
        }
        PackageRefusal::NoAnswer { package, why } => no_answer(package.as_str(), why),
        PackageRefusal::Unusable { package, why } => {
            let about = match why {
                UnpackError::NeedsANativePart(_) => Msg::RequestPackageNative,
                UnpackError::OutsideItsFolder(_) | UnpackError::NotAFile(_) => {
                    Msg::RequestPackageBadFiles
                }
                UnpackError::Unreadable | UnpackError::Stopped | UnpackError::LargerThan(_) => {
                    Msg::RequestPackageUnreadable
                }
            };
            unusable(package, about)
        }
        PackageRefusal::OutsideItsRegistry(id) => unusable(id, Msg::RequestPackageElsewhere),
        PackageRefusal::NotPlanned(error) => not_planned(error),
        PackageRefusal::HoldsASecret => {
            simple(Msg::RequestFailAgreed, Msg::RequestPackageHoldsASecret)
        }
        PackageRefusal::Stopped => simple(Msg::RequestStopped, Msg::RequestStoppedAbout),
        PackageRefusal::Failed(why) => {
            let (title, refused) = simple(Msg::RequestPackageFailed, Msg::RequestFailNotSent);
            let reason = Some(why.clone());
            let again = Some(Msg::RequestPackageTryAgain);
            (
                title,
                Refused {
                    reason,
                    again,
                    ..refused
                },
            )
        }
    }
}

pub(in crate::screens::request) fn in_short(refusal: &PackageRefusal) -> Msg {
    match refusal {
        PackageRefusal::Declined(id) | PackageRefusal::OnlyTheUser(id) => {
            let (name, version) = named(id);
            Msg::RequestPackageNotDownloaded { name, version }
        }
        PackageRefusal::HoldsASecret => Msg::RequestPackageHoldsASecret,
        refusal => of_a_package(refusal, false).0,
    }
}
