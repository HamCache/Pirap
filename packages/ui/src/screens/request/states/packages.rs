use std::collections::BTreeSet;

use pirap_application::ports::{
    PackageQuestion, PackageRefusal, PackageToDownload, ScriptError, ScriptFault, ScriptMoment,
};
use pirap_application::{ScriptReport, SendProblem, StoppedByScript, WhyStopped};
use pirap_domain::{PackageChecksum, PackageId, WrongPackage};

use super::answer::create_order_script;
use super::{changed, in_orders};
use crate::screens::request::model::{Downloading, Question, RequestModel};
use crate::screens::request::outcome::Reply;

fn id(text: &str) -> PackageId {
    text.parse().expect("the packages of the states are valid")
}

fn question(sending: RequestModel, wanted: &str, others: &[(&str, Option<u64>)]) -> RequestModel {
    let one = |text: &str, size| PackageToDownload { id: id(text), size };
    let wanted = id(wanted);
    let first = others.first().map_or(Some(41_000), |(_, size)| *size);
    let mut packages = vec![PackageToDownload {
        id: wanted.clone(),
        size: first,
    }];
    packages.extend(others.iter().map(|(text, size)| one(text, *size)));
    let host = match wanted.name.registry() {
        pirap_domain::Registry::Npm => "registry.npmjs.org",
        pirap_domain::Registry::Jsr => "npm.jsr.io",
    };
    let asked = PackageQuestion {
        script: create_order_script(ScriptMoment::BeforeRequest),
        line: Some(1),
        size: packages.iter().filter_map(|package| package.size).sum(),
        wanted,
        packages,
        hosts: BTreeSet::from([host.to_owned()]),
        used: 31_200_000,
        most: 50_000_000,
    };
    RequestModel {
        question: Some(Question::Packages {
            question: 1,
            path: in_orders("create-order"),
            asked: Box::new(asked),
        }),
        ..sending
    }
}

fn downloading(mut sending: RequestModel) -> RequestModel {
    if let Some(page) = &mut sending.page {
        page.downloading = Some(Downloading {
            moment: ScriptMoment::BeforeRequest,
            done: 500_000,
            total: Some(1_100_000),
            number: 3,
            of: 6,
        });
    }
    sending
}

fn refused(refusal: PackageRefusal) -> RequestModel {
    let stopped = StoppedByScript {
        place: create_order_script(ScriptMoment::BeforeRequest),
        why: WhyStopped::Failed(ScriptError {
            fault: ScriptFault::Package(Box::new(refusal)),
            line: Some(1),
            column: Some(1),
        }),
        report: ScriptReport::default(),
    };
    let problem = SendProblem::ScriptStopped(Box::new(stopped));
    changed(|page| {
        page.is_in_the_lock = true;
        page.reply = Reply::Failed(problem);
    })
}

pub(super) fn state(name: &str, sending: RequestModel) -> Option<RequestModel> {
    let many = [
        ("npm:ajv@8.17.1", Some(860_000)),
        ("npm:fast-deep-equal@3.1.3", Some(13_000)),
        ("npm:json-schema-traverse@1.0.0", Some(22_000)),
        ("npm:require-from-string@2.0.2", Some(4_000)),
        ("npm:fast-uri@3.0.3", Some(110_000)),
    ];
    let many_more = [
        ("npm:punycode@2.3.1", Some(32_000)),
        ("npm:uri-js@4.4.1", Some(450_000)),
        ("npm:tslib@2.8.1", Some(90_000)),
        ("npm:semver@7.6.3", Some(95_000)),
        ("npm:yallist@4.0.0", Some(15_000)),
    ];
    let model = match name {
        "package" => question(sending, "npm:ajv-formats@3.0.1", &many),
        "package-many" => question(
            sending,
            "npm:ajv-formats@3.0.1",
            &[many, many_more].concat(),
        ),
        "package-jsr" => question(sending, "jsr:@std/encoding@1.0.5", &[]),
        "package-unsized" => question(
            sending,
            "jsr:@std/path@1.0.8",
            &[("jsr:@std/internal@1.0.5", None)],
        ),
        "package-loading" => downloading(sending),
        "package-no" => refused(PackageRefusal::Declined(id("npm:ajv-formats@3.0.1"))),
        "package-differs" => refused(PackageRefusal::ChecksumDiffers {
            package: id("npm:ajv-formats@3.0.1"),
            saved: PackageChecksum::of(b"the file of the lock"),
            received: PackageChecksum::of(b"another file"),
        }),
        "package-version" => refused(PackageRefusal::Wrong(WrongPackage::NoExactVersion {
            typed: "npm:ajv-formats".to_owned(),
            example: "npm:ajv-formats@3.0.1".to_owned(),
        })),
        "package-large" => refused(PackageRefusal::TooLarge {
            package: id("npm:typescript@5.6.3"),
            size: Some(22_500_000),
            present: 31_200_000,
            most: 50_000_000,
        }),
        "package-team" => refused(PackageRefusal::Wrong(WrongPackage::OfATeam(
            "@team/price-rules".to_owned(),
        ))),
        _ => return None,
    };
    Some(model)
}
