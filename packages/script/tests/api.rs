#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::collections::BTreeSet;

use common::{Host, after, json_answer, order, run};
use pirap_application::ports::{ScriptMoment, ScriptOrder};
use pirap_domain::request::{Body, RawLanguage};
use pirap_script::supported;

fn order_of(moment: ScriptMoment, source: &str) -> ScriptOrder {
    let mut made = match moment {
        ScriptMoment::BeforeRequest => order(source),
        ScriptMoment::AfterAnswer => after(source, json_answer("{\"id\":7}")),
    };
    made.request.body = Body::Raw {
        language: RawLanguage::Text,
        text: "text".to_owned(),
    };
    made
}

fn look_up(name: &str, is_function: bool) -> String {
    let (owner, last) = name.rsplit_once('.').unwrap_or(("globalThis", name));
    format!(
        "const owner = Object({owner});\n\
         if (!('{last}' in owner)) throw new Error('missing');\n\
         let found;\n\
         try {{ found = owner['{last}']; }} catch (error) {{ if (error.name !== 'AssertionError') throw error; }}\n\
         if ({is_function} && typeof found !== 'function') throw new Error(`a ${{typeof found}}`);"
    )
}

#[test]
fn every_listed_name_exists_in_the_engine_when_it_says_so() {
    let mut wrong = Vec::new();
    for entry in supported() {
        for moment in [ScriptMoment::BeforeRequest, ScriptMoment::AfterAnswer] {
            let is_function = entry.signature.starts_with('(') || entry.signature == "class";
            let made = order_of(moment, &look_up(entry.name, is_function));
            let error = run(&made, &Host::silent()).error;
            let is_offered = entry.only_in.is_none_or(|only| only == moment);
            match error {
                Some(error) if is_offered => {
                    wrong.push(format!("{} {moment:?}: {error}", entry.name));
                }
                None if !is_offered && entry.name != "pm.execution.skipRequest" => {
                    wrong.push(format!("{} also works {moment:?}", entry.name));
                }
                _ => {}
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn every_name_of_pm_and_postman_is_listed() {
    const LEFT_OUT: &[&str] = &[
        "pm.iterationData.clear",
        "pm.iterationData.replaceIn",
        "pm.iterationData.set",
        "pm.iterationData.unset",
        "pm.request.body.disabled",
        "pm.request.body.file",
        "pm.request.body.options",
        "pm.request.body.toJSON",
        "pm.request.to",
        "pm.request.update",
        "pm.request.url.auth",
        "pm.request.url.toJSON",
        "pm.request.url.write",
        "pm.response.contentInfo",
        "pm.response.details",
        "pm.response.toJSON",
        "pm.variables.clear",
    ];
    let host = Host::silent();
    let source = "for (const path of ['pm', 'pm.info', 'pm.execution', 'pm.variables', 'pm.environment', 'pm.collectionVariables', \
         'pm.globals', 'pm.iterationData', 'pm.request', 'pm.request.url', 'pm.request.body', 'pm.response', \
         'pm.cookies.jar()', 'postman', 'console']) {\n\
           const owner = eval(path);\n\
           const parts = Object.getPrototypeOf(owner) === Object.prototype ? [owner] : [owner, Object.getPrototypeOf(owner)];\n\
           for (const part of parts) for (const name of Object.getOwnPropertyNames(part)) {\n\
             if (name !== 'constructor' && !(name === 'toJSON' && /iables|ment$|globals|Data/.test(path))) console.log(`${path}.${name}`);\n\
           }\n\
         }";
    let outcome = run(&order_of(ScriptMoment::AfterAnswer, source), &host);
    assert_eq!(outcome.error, None);
    let listed: BTreeSet<&str> = supported().iter().map(|entry| entry.name).collect();
    let refused: BTreeSet<&str> = [
        "pm.vault",
        "pm.visualizer",
        "pm.require",
        "pm.message",
        "pm.mock",
        "pm.state",
        "pm.datasets",
        "pm.getData",
        "pm.execution.runRequest",
        "pm.request.auth",
        "pm.request.authorizeUsing",
        "pm.request.certificate",
        "pm.request.proxy",
        "pm.response.dataURI",
        "pm.response.encoding",
        "pm.response.originalRequest",
        "pm.response.stream",
    ]
    .into();
    let lines = host.lines();
    assert!(lines.len() > 100, "{}", lines.len());
    let forgotten: Vec<&String> = lines
        .iter()
        .filter(|name| {
            let name = name.as_str();
            !listed.contains(name) && !refused.contains(name) && !LEFT_OUT.contains(&name)
        })
        .collect();
    assert!(forgotten.is_empty(), "{forgotten:#?}");
    for name in &refused {
        assert!(!listed.contains(name), "{name}");
        let error = run(&order_of(ScriptMoment::AfterAnswer, name), &Host::silent()).error;
        assert_eq!(
            error.unwrap().to_string(),
            format!("{name} is not supported")
        );
    }
}
