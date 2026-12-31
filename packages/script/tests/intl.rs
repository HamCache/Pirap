#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use common::{Host, order, run};
use pirap_application::ports::ScriptFault;

const MOMENT: &str = "const moment = new Date(Date.UTC(2024, 0, 5, 13, 4, 5, 67));";

#[test]
fn intl_writes_what_node_writes() {
    for (source, wanted) in [
        (
            "new Intl.NumberFormat('en-US', { minimumFractionDigits: 2 }).format(1234)",
            "1,234.00",
        ),
        ("Intl.NumberFormat('en-US').format(-0.5)", "-0.5"),
        (
            "new Intl.NumberFormat('en-CA', { style: 'currency', currency: 'CAD' }).format(9.995)",
            "$10.00",
        ),
        (
            "new Intl.NumberFormat('en-US', { style: 'currency', currency: 'THB' }).format(1234.5)",
            "THB\u{a0}1,234.50",
        ),
        (
            "new Intl.NumberFormat('en', { maximumSignificantDigits: 3 }).format(123456)",
            "123,000",
        ),
        (
            "new Intl.DateTimeFormat('en-CA', { timeZone: 'UTC' }).formatToParts(moment).map((part) => part.type).join()",
            "year,literal,month,literal,day",
        ),
        (
            "new Intl.DateTimeFormat('en-US', { timeZone: 'asia/bangkok' }).resolvedOptions().timeZone",
            "Asia/Bangkok",
        ),
        (
            "Intl.DateTimeFormat('en-GB', { timeZone: '+05:30', timeStyle: 'short' }).format(moment)",
            "18:34",
        ),
        (
            "['file10', 'file9', 'File9'].sort(new Intl.Collator('en', { numeric: true }).compare).join()",
            "file9,File9,file10",
        ),
        (
            "Intl.DateTimeFormat.supportedLocalesOf(['th-TH', 'en-US']).join()",
            "en-US",
        ),
        ("Object.prototype.toString.call(Intl)", "[object Intl]"),
    ] {
        let host = Host::silent();
        let outcome = run(&order(&format!("{MOMENT}\nconsole.log({source});")), &host);
        assert_eq!(outcome.error, None, "{source}");
        assert_eq!(host.lines(), [wanted], "{source}");
    }
}

#[test]
fn a_locale_text_that_pirap_cannot_write_ends_the_script_with_its_line() {
    for source in [
        "moment.toLocaleString('th-TH')",
        "moment.toLocaleDateString('de-DE')",
        "moment.toLocaleString('en-US', { timeZoneName: 'short' })",
        "moment.toLocaleString('en-US', { timeStyle: 'full' })",
        "moment.toLocaleDateString('en-US', { year: 'numeric', day: 'numeric' })",
        "moment.toLocaleDateString('en-US', { calendar: 'buddhist' })",
        "(1).toLocaleString('de-DE')",
        "(1).toLocaleString('en-US', { style: 'unit', unit: 'liter' })",
        "(1).toLocaleString('en-US', { notation: 'compact' })",
        "'ก'.localeCompare('ข')",
        "'a'.localeCompare('b', 'sv-SE')",
        "'I'.toLocaleLowerCase('tr')",
        "new Intl.PluralRules('en-US')",
        "new Intl.RelativeTimeFormat('en-US')",
        "new Intl.NumberFormat('en-US').formatRange(1, 2)",
    ] {
        let script = format!("{MOMENT}\ntry {{ {source}; }} catch {{ }}");
        let error = run(&order(&script), &Host::silent()).error;
        let error = error.unwrap_or_else(|| panic!("{source} went on"));
        assert!(
            matches!(error.fault, ScriptFault::NotSupported(_)),
            "{source}: {error}"
        );
        assert_eq!(error.line, Some(2), "{source}");
    }
}

#[test]
fn a_date_in_a_time_zone_follows_its_summer_time() {
    let host = Host::silent();
    let source = "for (const month of [0, 6]) console.log(new Date(Date.UTC(2024, month, 5, 12)).toLocaleTimeString('en-US', { timeZone: 'America/New_York' }));";
    let error = run(&order(source), &host).error;
    assert_eq!(error, None);
    assert_eq!(host.lines(), ["7:00:00 AM", "8:00:00 AM"]);
}
