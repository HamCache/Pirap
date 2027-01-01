#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::time::{Duration, Instant};

use common::{Host, Secrets, after, json_answer, order, run};
use pirap_application::ports::{
    MOST_BYTES_OF_A_PAGE, ScriptFault, ScriptOutcome, TemplateFault, Visual, VisualPage,
    VisualProblem,
};

const LONGEST_LOOK: Duration = Duration::from_secs(8);

fn outcome_of(source: &str) -> ScriptOutcome {
    run(&order(source), &Host::silent())
}

fn page_in(outcome: ScriptOutcome) -> VisualPage {
    assert_eq!(outcome.error, None);
    match outcome.visual {
        Some(Visual::Page(page)) => page,
        other => panic!("no page but {other:?}"),
    }
}

fn page_of(source: &str) -> VisualPage {
    page_in(outcome_of(source))
}

fn problem_of(source: &str) -> VisualProblem {
    let outcome = outcome_of(source);
    assert_eq!(outcome.error, None);
    match outcome.visual {
        Some(Visual::Problem(problem)) => problem,
        other => panic!("no problem but {other:?}"),
    }
}

#[test]
fn a_page_is_drawn_from_a_template_and_the_answer() {
    let source = "pm.visualizer.set(`{{#each items}}<li>{{@index}} {{name}}</li>{{/each}}`, pm.response.json());";
    let answer = json_answer(r#"{"items": [{"name": "Tea"}, {"name": "<b>"}]}"#);
    let page = page_in(run(&after(source, answer), &Host::silent()));
    assert_eq!(page.html, "<li>0 Tea</li><li>1 &lt;b&gt;</li>");
    assert_eq!(page.data, r#"{"items":[{"name":"Tea"},{"name":"<b>"}]}"#);
}

#[test]
fn a_page_needs_no_data_and_takes_the_options_of_handlebars() {
    let page = page_of("pm.visualizer.set('{{{a}}}<p>plain</p>')");
    assert_eq!(
        (page.html.as_str(), page.data.as_str()),
        ("<p>plain</p>", "{}")
    );
    let page = page_of("pm.visualizer.set('{{a}}', {a: '<i>'}, {noEscape: true})");
    assert_eq!(page.html, "<i>");
}

#[test]
fn the_last_page_wins_and_clear_takes_it_away() {
    assert_eq!(
        page_of("pm.visualizer.set('one'); pm.visualizer.set('two')").html,
        "two"
    );
    let outcome = outcome_of("pm.visualizer.set('one'); pm.visualizer.clear()");
    assert_eq!(outcome.visual, Some(Visual::Cleared));
    assert_eq!(outcome_of("1;").visual, None);
}

#[test]
fn inputs_of_another_type_stop_the_script_with_the_words_of_postman() {
    for (call, wanted) in [
        (
            "pm.visualizer.set(3)",
            "Error: Invalid template. Template must be of type string, found number",
        ),
        (
            "pm.visualizer.set('a', 'b')",
            "Error: Invalid data. Data must be an object, found string",
        ),
        (
            "pm.visualizer.set('a', {}, 7)",
            "Error: Invalid options. Options must be an object, found number",
        ),
    ] {
        let outcome = outcome_of(call);
        let fault = outcome.error.map(|error| error.fault);
        assert_eq!(fault, Some(ScriptFault::Thrown(wanted.to_owned())));
        assert_eq!(outcome.visual, None);
    }
}

#[test]
fn no_secret_leaves_in_a_page_its_data_or_its_problem() {
    let host = |secrets: &[&str]| Host {
        secrets: Secrets(secrets.iter().map(|&one| one.to_owned()).collect()),
        ..Host::silent()
    };
    let host_of_all = host(&["made=up&key", "80412233"]);
    let source = "pm.visualizer.set('<p>made=up&key</p>{{#each all}}<i>{{this}}</i>{{/each}}',
        {all: ['made=up&key', 80412233, 7], 'made=up&key': 'x'})";
    let page = page_in(run(&order(source), &host_of_all));
    assert_eq!(page.html, "<p>***</p><i>***</i><i>***</i><i>7</i>");
    assert_eq!(page.data, r#"{"all":["***","***",7],"***":"x"}"#);
    let source = "pm.visualizer.set('{{#if made=up&key}}')";
    let shown = match run(&order(source), &host_of_all).visual {
        Some(Visual::Problem(problem)) => problem.to_string(),
        other => panic!("{other:?}"),
    };
    assert_eq!(shown, "{{#if ***}} is not closed, add {{/if}} after line 1");
}

#[test]
fn the_same_template_has_the_same_mark_whatever_the_data_or_secret() {
    let mark = |secret: &str, n: u32, tail: &str| {
        let host = Host {
            secrets: Secrets(vec![secret.to_owned()]),
            ..Host::silent()
        };
        let source = format!("pm.visualizer.set('{secret}{{{{n}}}}{tail}', {{n: {n}}})");
        page_in(run(&order(&source), &host)).template
    };
    assert_eq!(mark("first-key", 1, ""), mark("second-key", 2, ""));
    assert_ne!(mark("first-key", 1, ""), mark("first-key", 1, "!"));
}

#[test]
fn a_block_left_open_is_told_with_its_line_in_the_script_and_what_to_add() {
    let source = "const rows = pm.info;\npm.visualizer.set(`\n<table>\n  {{#each items}}\n  <tr><td>{{name}}<br></td></tr>\n</table>\n`, {});";
    let problem = problem_of(source);
    assert_eq!(problem.line, Some(4));
    assert_eq!(
        problem.fault,
        TemplateFault::Unclosed {
            opened: "{{#each items}}".to_owned(),
            missing: "{{/each}}".to_owned(),
            template_line: 3,
            after_line: 4,
        }
    );
    let crossed = problem_of("pm.visualizer.set('{{#if a}}{{#each b}}{{/if}}')");
    assert!(crossed.to_string().starts_with("{{#each b}} is not closed"));
}

#[test]
fn a_megabyte_of_open_tags_after_an_open_block_is_told_in_time() {
    let start = Instant::now();
    let problem = problem_of("pm.visualizer.set('{{#if a}}' + '<'.repeat(1000000))");
    assert!(matches!(problem.fault, TemplateFault::Unclosed { .. }));
    assert!(start.elapsed() < LONGEST_LOOK, "{:?}", start.elapsed());
}

#[test]
fn another_wrong_template_is_told_with_its_line() {
    let problem = problem_of("\npm.visualizer.set(`<p>\n{{a b=}}\n</p>`)");
    assert!(problem.to_string().contains("Parse error on line 2"));
    assert_eq!(problem.line, Some(3));
    let problem = problem_of("\n\npm.visualizer.set(`{{missing 1}}`)");
    assert!(problem.to_string().contains("missing"), "{problem}");
    assert_eq!(problem.line, Some(3));
    let built =
        problem_of("const open = '{{#if a}}';\npm.visualizer.set(['<p>', open].join('\\n'))");
    assert_eq!(built.line, Some(1));
}

#[test]
fn a_page_over_the_limit_is_a_problem_with_its_line() {
    let half = MOST_BYTES_OF_A_PAGE / 2;
    let too_large = VisualProblem {
        fault: TemplateFault::TooLarge {
            most_bytes: MOST_BYTES_OF_A_PAGE,
        },
        line: Some(2),
    };
    let data = format!("\npm.visualizer.set('a', {{a: 'x'.repeat({MOST_BYTES_OF_A_PAGE})}})");
    assert_eq!(problem_of(&data), too_large);
    let page = format!("\npm.visualizer.set('{{{{a}}}}{{{{a}}}}', {{a: 'x'.repeat({half})}})");
    assert_eq!(problem_of(&page), too_large);
    let fits = format!("pm.visualizer.set('a', {{a: 'x y '.repeat({})}})", half / 4);
    assert_eq!(page_of(&fits).html, "a");
}

#[test]
fn a_page_cannot_be_read_back_by_the_script() {
    let outcome = outcome_of("pm.getData(() => {})");
    let fault = outcome.error.map(|error| error.fault);
    assert_eq!(
        fault,
        Some(ScriptFault::NotSupported("pm.getData".to_owned()))
    );
}
