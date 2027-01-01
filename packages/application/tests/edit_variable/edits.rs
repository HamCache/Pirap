use std::collections::BTreeMap;
use std::sync::Arc;

use pirap_application::ports::{DocumentStore, LoadedDocument, StoreError};
use pirap_application::save_guard::{Answer, Answers, Finding};
use pirap_application::session::{
    CardSlot, Conflict, DraftBeside, NewName, Notice, SaveOutcome, SessionError, ShownValue,
    Standing, VariableCard, VariableSaved, VariableUndo, VariableUndone, WhyAsk, WorkspaceSession,
};
use pirap_application::{EditError, VariableEdit};
use pirap_domain::{
    Actor, ClientName, DocPath, Document, Event, Globals, Group, Level, RunValue, SecretValue,
    TextProblem, ValueSource, Variable, WhyUnreadable, Workspace,
};

use crate::lab::{Lab, dev, environment, head, name, pairs, set, shown, slot, staging};

const PIN: &str = "4711";
const LOOKS_SECRET: &str = "Bearer made-up-token-55";

fn path(text: &str) -> DocPath {
    text.parse().unwrap()
}

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn refunds() -> DocPath {
    path("collections/orders/refunds/folder.yaml")
}

fn create() -> DocPath {
    path("collections/orders/create.yaml")
}

fn refund() -> DocPath {
    path("collections/orders/refunds/refund.yaml")
}

fn group(values: &[(&str, &str)]) -> Group {
    let values = values.iter();
    Group {
        variables: values
            .map(|(variable, value)| Variable::plain(name(variable), *value))
            .collect(),
        ..Group::default()
    }
}

fn globals(values: &[(&str, &str)]) -> Document {
    Document::Globals(Globals {
        variables: group(values).variables,
        ..Globals::default()
    })
}

fn with_secret(mut document: Document, variable: &str) -> Document {
    let variables = document.variables_mut().unwrap();
    variables.push(Variable::secret(name(variable)));
    document
}

fn shop() -> Lab {
    let lab = Lab::new([
        (orders(), Document::Collection(group(&[("base_url", "c")]))),
        (refunds(), Document::Folder(group(&[]))),
        (dev(), environment(&[("base_url", "d"), ("other", "o")])),
        (
            staging(),
            with_secret(environment(&[("base_url", "s")]), "refund_pin"),
        ),
    ]);
    lab.put_secret(&staging(), "refund_pin", "8822-staging");
    lab
}

fn opened(lab: &Lab) -> Arc<WorkspaceSession> {
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    lab.take_notices();
    session
}

fn card(session: &WorkspaceSession, variable: &str) -> VariableCard {
    session.variable_card(&create(), &name(variable), &BTreeMap::new())
}

fn vars(session: &WorkspaceSession, variable: &str) -> CardSlot {
    card(session, variable).collection.unwrap()
}

fn chosen(session: &WorkspaceSession, variable: &str) -> CardSlot {
    card(session, variable).environment
}

fn plain(text: &str) -> Option<ShownValue> {
    Some(ShownValue::Plain(text.to_owned()))
}

const HIDDEN: Option<ShownValue> = Some(ShownValue::Secret {
    is_on_this_computer: true,
});

fn save_in(
    session: &WorkspaceSession,
    slot: &CardSlot,
    variable: &str,
    value: &str,
    answer: Option<Answer>,
) -> Result<VariableSaved, SessionError> {
    let value = SecretValue::new(value);
    session.save_variable(&slot.place, &name(variable), &value, answer, &Actor::User)
}

fn save(session: &WorkspaceSession, variable: &str, value: &str) -> VariableSaved {
    save_in(session, &chosen(session, variable), variable, value, None).unwrap()
}

fn saved(outcome: VariableSaved) -> VariableUndo {
    match outcome {
        VariableSaved::Saved(undo) => undo,
        other => panic!("it is not saved: {other:?}"),
    }
}

fn undo(session: &WorkspaceSession, undo: &VariableUndo) -> VariableUndone {
    session.undo_variable(undo, &Actor::User).unwrap()
}

fn loaded(lab: &Lab, path: &DocPath) -> Option<LoadedDocument> {
    lab.workspace.documents.load(path).ok()
}

fn files(lab: &Lab) -> Vec<Option<LoadedDocument>> {
    let paths = [orders(), refunds(), dev(), staging(), DocPath::globals()];
    paths.iter().map(|path| loaded(lab, path)).collect()
}

fn text_of(lab: &Lab, path: &DocPath) -> String {
    let document = loaded(lab, path).unwrap().document;
    serde_json::to_string(&document).unwrap()
}

fn last_change(lab: &Lab) -> (DocPath, String, Option<String>, Option<String>) {
    match lab.events().pop().unwrap().1 {
        Event::VariableChanged {
            document,
            name,
            from,
            to,
        } => {
            let text = |value: pirap_domain::RedactedText| value.as_str().to_owned();
            (document, name.to_string(), from.map(text), to.map(text))
        }
        other => panic!("another event: {other:?}"),
    }
}

fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

#[test]
fn the_card_shows_both_places_and_which_one_wins() {
    let lab = shop();
    let session = opened(&lab);
    let both = card(&session, "base_url");
    let slots = |card: &VariableCard| {
        let slots = [card.collection.as_ref().unwrap(), &card.environment];
        slots.map(|slot| (slot.value.clone(), slot.standing))
    };
    assert_eq!(
        slots(&both),
        [
            (plain("c"), Standing::Overridden),
            (plain("d"), Standing::InUse)
        ]
    );
    let in_use = both.in_use.unwrap();
    assert_eq!(Some(in_use.value), plain("d"));
    assert_eq!(in_use.level, Level::Environment);
    assert_eq!(in_use.source, ValueSource::Document);
    assert_eq!(in_use.holder.unwrap().document, dev());

    session.switch_environment(None, &Actor::User).unwrap();
    let without = card(&session, "base_url");
    assert_eq!(
        slots(&without),
        [(plain("c"), Standing::InUse), (None, Standing::Empty)]
    );
    assert_eq!(without.environment.place.path(), &DocPath::globals());

    let nothing = card(&session, "coupon_code");
    assert_eq!(nothing.in_use, None);
    assert_eq!(
        slots(&nothing),
        [(None, Standing::Empty), (None, Standing::Empty)]
    );
}

#[test]
fn the_card_says_where_a_value_from_outside_both_places_is_from() {
    let lab = shop();
    lab.edit_outside(&refunds(), Document::Folder(group(&[("reason", "f")])));
    lab.edit_outside(&DocPath::globals(), globals(&[("only_global", "g")]));
    lab.put_local(&dev(), "base_url", "from-a-script");
    let session = opened(&lab);
    let origin = |used_in: &DocPath, variable: &str, run: &BTreeMap<_, _>| {
        let card = session.variable_card(used_in, &name(variable), run);
        let in_use = card.in_use.unwrap();
        let holder = in_use.holder.map(|holder| holder.document);
        assert_ne!(card.environment.standing, Standing::InUse);
        (Some(in_use.value), in_use.level, in_use.source, holder)
    };
    let no_run = BTreeMap::new();
    let folder = Level::Folder { depth: 0 };
    let document = ValueSource::Document;
    for used_in in [refund(), refunds()] {
        assert_eq!(
            origin(&used_in, "reason", &no_run),
            (plain("f"), folder, document, Some(refunds()))
        );
    }
    assert_eq!(card(&session, "reason").in_use, None, "not in this folder");
    assert_eq!(
        origin(&create(), "only_global", &no_run),
        (
            plain("g"),
            Level::Global,
            document,
            Some(DocPath::globals())
        )
    );
    assert_eq!(
        origin(&create(), "base_url", &no_run),
        (
            plain("from-a-script"),
            Level::Environment,
            ValueSource::LocalFile,
            Some(dev())
        )
    );
    assert_eq!(chosen(&session, "base_url").value, plain("d"));
    let run = BTreeMap::from([(name("base_url"), RunValue::Secret(SecretValue::new("r")))]);
    assert_eq!(
        origin(&create(), "base_url", &run),
        (HIDDEN, Level::Run, ValueSource::ThisRun, None)
    );
}

#[test]
fn a_document_outside_a_collection_has_one_place() {
    let lab = shop();
    lab.edit_outside(
        &DocPath::workspace(),
        Document::Workspace(Workspace::default()),
    );
    let session = opened(&lab);
    let card = session.variable_card(&DocPath::workspace(), &name("base_url"), &BTreeMap::new());
    assert_eq!(card.collection, None);
    assert_eq!(card.environment.value, plain("d"));
    assert_eq!(card.environment.standing, Standing::InUse);
}

#[test]
fn a_secret_stays_hidden_until_it_is_asked_for() {
    let lab = shop();
    lab.edit_outside(&dev(), with_secret(environment(&[]), "api_token"));
    lab.put_secret(&dev(), "api_token", "written-one");
    lab.put_local(&dev(), "api_token", "script-one");
    let session = opened(&lab);
    let shown = card(&session, "api_token");
    assert_eq!(shown.environment.value, HIDDEN);
    assert_eq!(
        shown.in_use.as_ref().unwrap().source,
        ValueSource::LocalFile
    );
    assert!(shown.is_secret_somewhere);
    let printed = format!("{shown:?}");
    assert!(!printed.contains("written-one") && !printed.contains("script-one"));
    let token = name("api_token");
    let written = session.reveal_written_secret(&dev(), &token).unwrap();
    assert_eq!(written.expose(), "written-one");
    assert!(matches!(
        lab.events().pop().unwrap().1,
        Event::SecretViewed { .. }
    ));
    let copied = session.copy_written_secret(&dev(), &token).unwrap();
    assert_eq!(copied.expose(), "written-one");
    assert!(matches!(
        lab.events().pop().unwrap().1,
        Event::SecretCopied { .. }
    ));
    let in_use = session.reveal_secret(&dev(), &token).unwrap();
    assert_eq!(in_use.expose(), "script-one");
}

#[test]
fn each_place_is_saved_alone_and_undone() {
    let lab = shop();
    let session = opened(&lab);
    for (variable, is_vars) in [("base_url", true), ("base_url", false), ("added", true)] {
        let before = files(&lab);
        let place = if is_vars { vars } else { chosen };
        let here = place(&session, variable);
        let document = here.place.path().clone();
        let undoing = saved(save_in(&session, &here, variable, "new", None).unwrap());
        assert_eq!(place(&session, variable).value, plain("new"));
        let after = files(&lab);
        let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
        assert_eq!(changed, 1);
        let old = (here.value.is_some()).then_some(if is_vars { "c" } else { "d" });
        let old = old.map(str::to_owned);
        let changed = |from, to| (document.clone(), variable.to_owned(), from, to);
        assert_eq!(last_change(&lab), changed(old.clone(), some("new")));

        assert_eq!(undo(&session, &undoing), VariableUndone::Undone);
        assert_eq!(files(&lab), before);
        assert_eq!(last_change(&lab), changed(some("new"), old));
        assert_eq!(place(&session, variable).value, here.value);
        let again = undo(&session, &undoing);
        assert_eq!(again, VariableUndone::ChangedElsewhere);
    }
}

#[test]
fn without_an_environment_the_value_goes_to_a_new_global() {
    let lab = shop();
    let session = lab.open();
    let undoing = saved(save(&session, "base_url", "g"));
    assert_eq!(
        loaded(&lab, &DocPath::globals()).unwrap().document,
        globals(&[("base_url", "g")])
    );
    assert_eq!(chosen(&session, "base_url").standing, Standing::Overridden);
    assert_eq!(undo(&session, &undoing), VariableUndone::Undone);
    assert_eq!(loaded(&lab, &DocPath::globals()), None);
    assert_eq!(chosen(&session, "base_url").value, None);
}

#[test]
fn a_value_that_did_not_change_is_not_written() {
    let lab = shop();
    let session = opened(&lab);
    let events = lab.events().len();
    assert_eq!(
        save(&session, "base_url", "d"),
        VariableSaved::NothingToSave
    );
    assert_eq!(save(&session, "absent", ""), VariableSaved::NothingToSave);
    assert_eq!(lab.events().len(), events);
}

#[test]
fn a_name_that_is_secret_anywhere_is_secret_where_it_is_added() {
    let lab = shop();
    let session = opened(&lab);
    assert!(card(&session, "refund_pin").is_secret_somewhere);
    let before = files(&lab);
    let undoing = saved(save(&session, "refund_pin", PIN));
    let after = loaded(&lab, &dev()).unwrap();
    assert_eq!(after.secrets[&slot("refund_pin")].expose(), PIN);
    assert!(!text_of(&lab, &dev()).contains(PIN));
    assert_eq!(chosen(&session, "refund_pin").value, HIDDEN);
    assert_eq!(
        last_change(&lab),
        (dev(), "refund_pin".to_owned(), None, some("***"))
    );
    assert!(!lab.history_text().contains(PIN));
    assert!(!format!("{undoing:?}").contains(PIN));
    assert_eq!(undo(&session, &undoing), VariableUndone::Undone);
    assert_eq!(files(&lab), before);
    assert!(!lab.history_text().contains(PIN));
}

#[test]
fn a_plain_value_of_a_name_that_is_secret_elsewhere_asks_first() {
    for (answer, is_secret) in [(Answer::KeepSecret, true), (Answer::SaveAsItIs, false)] {
        let lab = shop();
        lab.edit_outside(&dev(), environment(&[("refund_pin", "1234")]));
        let session = opened(&lab);
        let before = files(&lab);
        let asked = VariableSaved::NeedsAnswer(WhyAsk::SecretElsewhere(staging()));
        assert_eq!(save(&session, "refund_pin", PIN), asked);
        assert_eq!(files(&lab), before);
        let here = chosen(&session, "refund_pin");
        let answered = save_in(&session, &here, "refund_pin", PIN, Some(answer)).unwrap();
        let undoing = saved(answered);
        let after = loaded(&lab, &dev()).unwrap();
        assert_eq!(after.secrets.contains_key(&slot("refund_pin")), is_secret);
        assert_eq!(text_of(&lab, &dev()).contains(PIN), !is_secret);
        assert!(!lab.history_text().contains(PIN));
        let hidden = (dev(), "refund_pin".to_owned(), some("***"), some("***"));
        assert_eq!(last_change(&lab), hidden);
        assert_eq!(undo(&session, &undoing), VariableUndone::Undone);
        assert_eq!(files(&lab), before);
    }
}

#[test]
fn a_label_on_another_branch_or_in_a_draft_counts_too() {
    let lab = Lab::new([(dev(), environment(&[])), (staging(), environment(&[]))]);
    lab.edit_outside(&dev(), with_secret(environment(&[]), "on_main"));
    let session = opened(&lab);
    lab.workspace
        .documents
        .edit_outside(dev(), environment(&[]));
    lab.switch_git_to("feature");
    let add = VariableEdit::Add {
        name: name("in_a_draft"),
        value: SecretValue::new("x"),
    };
    session.edit_variable(&staging(), add).unwrap();
    session
        .edit_variable(&staging(), VariableEdit::LabelSecret(name("in_a_draft")))
        .unwrap();
    for variable in ["on_main", "in_a_draft"] {
        let _undo = saved(save(&session, variable, PIN));
        assert!(!text_of(&lab, &dev()).contains(PIN), "{variable}");
    }
}

#[test]
fn a_secret_that_no_known_document_labels_counts_too() {
    let lab = shop();
    lab.put_secret(&staging(), "of_an_unknown_branch", "kept-value");
    let session = opened(&lab);
    let _undo = saved(save(&session, "of_an_unknown_branch", PIN));
    assert!(!text_of(&lab, &dev()).contains(PIN));
}

#[test]
fn a_value_that_looks_secret_is_asked_about_before_anything_is_written() {
    let lab = shop();
    let session = opened(&lab);
    let before = files(&lab);
    let asked = VariableSaved::NeedsAnswer(WhyAsk::LooksSecret { copy_of: None });
    assert_eq!(save(&session, "base_url", LOOKS_SECRET), asked);
    assert_eq!(save(&session, "fresh", LOOKS_SECRET), asked);
    assert_eq!(files(&lab), before);
    let answer = |answer| {
        let here = chosen(&session, "base_url");
        saved(save_in(&session, &here, "base_url", LOOKS_SECRET, Some(answer)).unwrap())
    };

    let undoing = answer(Answer::KeepSecret);
    assert!(!text_of(&lab, &dev()).contains(LOOKS_SECRET));
    let secret = &loaded(&lab, &dev()).unwrap().secrets[&slot("base_url")];
    assert_eq!(secret.expose(), LOOKS_SECRET);
    assert_eq!(undo(&session, &undoing), VariableUndone::Undone);

    let undoing = answer(Answer::SaveAsItIs);
    assert!(text_of(&lab, &dev()).contains(LOOKS_SECRET));
    assert!(!lab.history_text().contains("made-up-token-55"));
    assert_eq!(undo(&session, &undoing), VariableUndone::Undone);
    assert_eq!(
        save(&session, "base_url", LOOKS_SECRET),
        asked,
        "it asks again"
    );

    let undoing = answer(Answer::NotASecret);
    assert_eq!(undo(&session, &undoing), VariableUndone::Undone);
    assert_eq!(files(&lab), before);
    let _undo = saved(save(&session, "base_url", LOOKS_SECRET));
}

#[test]
fn a_copy_of_a_labelled_secret_names_its_variable() {
    let lab = shop();
    let session = opened(&lab);
    let VariableSaved::NeedsAnswer(WhyAsk::LooksSecret {
        copy_of: Some(holder),
    }) = save(&session, "base_url", "x-8822-staging")
    else {
        panic!("a copy is asked about");
    };
    assert_eq!(holder.document, staging());
    assert_eq!(holder.variable, name("refund_pin"));
}

#[test]
fn what_was_kept_in_the_file_before_is_not_asked_about() {
    let lab = shop();
    lab.edit_outside(
        &dev(),
        environment(&[("password", "kept-as-it-is"), ("base_url", "d")]),
    );
    let session = opened(&lab);
    let _undo = saved(save(&session, "base_url", "new"));
}

#[test]
fn an_mcp_client_is_not_asked_and_its_secret_is_labelled() {
    let lab = shop();
    let session = opened(&lab);
    let client = ClientName::parse("a client").unwrap();
    let place = chosen(&session, "base_url").place;
    let outcome = session.save_variable(
        &place,
        &name("base_url"),
        &SecretValue::new(LOOKS_SECRET),
        Some(Answer::NotASecret),
        &Actor::Mcp { client },
    );
    let _undo = saved(outcome.unwrap());
    assert!(!text_of(&lab, &dev()).contains(LOOKS_SECRET));
}

#[test]
fn a_name_that_is_a_secret_is_refused() {
    let lab = shop();
    let session = opened(&lab);
    let before = files(&lab);
    let refused = save_in(
        &session,
        &chosen(&session, LOOKS_SECRET),
        LOOKS_SECRET,
        "1",
        Some(Answer::SaveAsItIs),
    );
    assert_eq!(refused, Err(SessionError::NameLooksSecret));
    assert_eq!(files(&lab), before);
}

#[test]
fn typing_over_a_script_clears_only_the_value_of_that_place() {
    let lab = shop();
    for path in [dev(), orders()] {
        lab.put_local(&path, "base_url", "from-a-script");
        lab.put_local(&path, "script_only", "s");
    }
    let session = opened(&lab);
    let before = files(&lab);
    for (variable, typed) in [("base_url", "new"), ("base_url", "d"), ("script_only", "t")] {
        let undoing = saved(save(&session, variable, typed));
        let left = loaded(&lab, &dev()).unwrap().locals;
        assert!(!left.contains_key(&name(variable)));
        assert_eq!(left.len(), 1, "the other script value stays");
        assert_eq!(loaded(&lab, &orders()), before[0]);
        assert_eq!(chosen(&session, variable).standing, Standing::InUse);
        let from = if variable == "base_url" {
            "from-a-script"
        } else {
            "s"
        };
        let change = (dev(), variable.to_owned(), some(from), some(typed));
        assert_eq!(last_change(&lab), change);
        assert_eq!(undo(&session, &undoing), VariableUndone::Undone);
        assert_eq!(files(&lab), before);
        let source = card(&session, variable).in_use.unwrap().source;
        assert_eq!(source, ValueSource::LocalFile);
    }
}

#[test]
fn typing_over_a_secret_of_a_script_clears_it_and_the_undo_brings_it_back() {
    let lab = shop();
    lab.put_secret_of_a_script(&dev(), "base_url", "made-up-secret");
    let session = opened(&lab);
    let before = files(&lab);
    let shown = card(&session, "base_url");
    assert_eq!(shown.environment.standing, Standing::Overridden);
    let in_use = shown.in_use.unwrap();
    assert_eq!(in_use.source, ValueSource::SecretFromScript);
    assert_eq!(Some(in_use.value), HIDDEN);
    for typed in ["new", "d"] {
        let undoing = saved(save(&session, "base_url", typed));
        assert!(loaded(&lab, &dev()).unwrap().secrets.is_empty());
        assert_eq!(chosen(&session, "base_url").standing, Standing::InUse);
        assert_eq!(undo(&session, &undoing), VariableUndone::Undone);
        assert_eq!(files(&lab), before);
    }
}

#[test]
fn an_open_draft_is_neither_saved_nor_lost_nor_in_conflict() {
    let lab = shop();
    let session = opened(&lab);
    session.edit_variable(&dev(), set("other", "mine")).unwrap();
    session.flush().unwrap();
    assert_eq!(
        chosen(&session, "base_url").draft,
        DraftBeside::OfOtherVariables
    );
    let check_draft = |base_url: &str| {
        let values = [("base_url", base_url), ("other", "mine")];
        assert_eq!(shown(&session, &dev()), pairs(&values));
        let draft = session.document(&dev()).unwrap().summary.draft.unwrap();
        assert_eq!((draft.changes, draft.conflict), (1, None));
        let (text, _) = lab.draft_on_disk("main", &dev()).unwrap();
        assert!(text.contains(base_url) && text.contains("mine"));
    };
    let undoing = saved(save(&session, "base_url", "new-url"));
    assert_eq!(
        loaded(&lab, &dev()).unwrap().document,
        environment(&[("base_url", "new-url"), ("other", "o")])
    );
    check_draft("new-url");
    assert_eq!(undo(&session, &undoing), VariableUndone::Undone);
    check_draft("d");

    let added = saved(save(&session, "added", "1"));
    let _secret = saved(save(&session, "refund_pin", PIN));
    assert_eq!(undo(&session, &added), VariableUndone::ChangedElsewhere);
    let outcome = session.save(&dev(), &Default::default(), &Actor::User);
    assert!(matches!(outcome, Ok(SaveOutcome::Saved { .. })));
    assert_eq!(
        loaded(&lab, &dev()).unwrap().document,
        with_secret(
            environment(&[("base_url", "d"), ("other", "mine"), ("added", "1")]),
            "refund_pin"
        )
    );
    let secrets = loaded(&lab, &dev()).unwrap().secrets;
    assert_eq!(secrets[&slot("refund_pin")].expose(), PIN);
}

#[test]
fn a_draft_of_the_same_variable_is_shown_and_keeps_the_card_from_saving() {
    let edits = [
        set("base_url", "mine"),
        VariableEdit::LabelSecret(name("base_url")),
        VariableEdit::Remove(name("base_url")),
        VariableEdit::Rename {
            from: name("base_url"),
            to: name("renamed"),
        },
    ];
    for edit in edits {
        let lab = shop();
        let session = opened(&lab);
        let before = files(&lab);
        session.edit_variable(&dev(), edit.clone()).unwrap();
        let here = chosen(&session, "base_url");
        assert_eq!(here.draft, DraftBeside::OfThisVariable, "{edit:?}");
        assert_ne!(here.value, plain("d"), "{edit:?}");
        let outcome = save(&session, "base_url", "new");
        assert_eq!(outcome, VariableSaved::IsInADraft, "{edit:?}");
        assert_eq!(files(&lab), before);
    }
}

#[test]
fn a_draft_that_only_covers_a_script_value_changes_the_variable_too() {
    let put_values: [fn(&Lab, &DocPath, &str, &str); 2] =
        [Lab::put_local, Lab::put_secret_of_a_script];
    for put_value in put_values {
        let lab = shop();
        put_value(&lab, &dev(), "base_url", "from-a-script");
        let session = opened(&lab);
        session.edit_variable(&dev(), set("base_url", "d")).unwrap();
        let here = chosen(&session, "base_url");
        assert_eq!(here.draft, DraftBeside::OfThisVariable);
        assert_eq!(save(&session, "base_url", "new"), VariableSaved::IsInADraft);
    }
}

#[test]
fn a_draft_in_conflict_stays_in_conflict() {
    let lab = shop();
    let session = opened(&lab);
    session.edit_variable(&dev(), set("other", "mine")).unwrap();
    lab.edit_outside(
        &dev(),
        environment(&[("base_url", "d"), ("other", "o"), ("more", "1")]),
    );
    let _undo = saved(save(&session, "base_url", "new"));
    let draft = session.document(&dev()).unwrap().summary.draft.unwrap();
    assert_eq!(draft.conflict, Some(Conflict::ChangedElsewhere));
    let values = [("base_url", "new"), ("other", "mine")];
    assert_eq!(shown(&session, &dev()), pairs(&values));
}

#[test]
fn an_edit_of_the_draft_during_the_save_is_kept() {
    let lab = shop();
    let session = opened(&lab);
    session.edit_variable(&dev(), set("other", "mine")).unwrap();
    let typing = session.clone();
    lab.workspace.documents.before_next_write(move || {
        typing
            .edit_variable(&dev(), set("base_url", "typed-meanwhile"))
            .unwrap();
    });
    let _undo = saved(save(&session, "base_url", "new"));
    let values = [("base_url", "typed-meanwhile"), ("other", "mine")];
    assert_eq!(shown(&session, &dev()), pairs(&values));
    let draft = session.document(&dev()).unwrap().summary.draft.unwrap();
    assert_eq!(draft.conflict, None);
    assert_eq!(
        loaded(&lab, &dev()).unwrap().document,
        environment(&[("base_url", "new"), ("other", "o")])
    );
}

#[test]
fn a_file_that_changed_elsewhere_keeps_what_the_others_wrote() {
    let lab = shop();
    let session = opened(&lab);
    let here = chosen(&session, "base_url");
    let documents = &lab.workspace.documents;
    documents.edit_outside(
        dev(),
        environment(&[("base_url", "d"), ("other", "theirs")]),
    );
    let _undo = saved(save_in(&session, &here, "base_url", "new", None).unwrap());
    let both = environment(&[("base_url", "new"), ("other", "theirs")]);
    assert_eq!(loaded(&lab, &dev()).unwrap().document, both);

    let here = chosen(&session, "base_url");
    documents.edit_outside(dev(), environment(&[("base_url", "theirs")]));
    let changed = VariableSaved::ChangedElsewhere;
    let outcome = save_in(&session, &here, "base_url", "mine", None).unwrap();
    assert_eq!(outcome, changed);
    let shown = chosen(&session, "base_url");
    assert_eq!(shown.value, plain("theirs"));
    let _undo = saved(save_in(&session, &shown, "base_url", "mine", None).unwrap());

    let here = chosen(&session, "base_url");
    lab.put_local(&dev(), "base_url", "a-script-ran");
    let outcome = save_in(&session, &here, "base_url", "again", None).unwrap();
    assert_eq!(outcome, changed);
}

#[test]
fn a_file_that_changes_during_the_save_is_left_alone() {
    let lab = shop();
    let session = opened(&lab);
    let documents = lab.workspace.documents.clone();
    let theirs = environment(&[("base_url", "theirs")]);
    let written = theirs.clone();
    lab.workspace
        .documents
        .before_next_write(move || documents.edit_outside(dev(), written));
    assert_eq!(
        save(&session, "base_url", "mine"),
        VariableSaved::ChangedElsewhere
    );
    assert_eq!(loaded(&lab, &dev()).unwrap().document, theirs);
    assert_eq!(chosen(&session, "base_url").value, plain("theirs"));
}

#[test]
fn two_windows_keep_the_work_of_each_other() {
    let lab = shop();
    let one = opened(&lab);
    let two = lab.open();
    let stale = [chosen(&two, "other"), chosen(&two, "base_url")];
    let undoing = saved(save(&one, "base_url", "one"));
    let _undo = saved(save_in(&two, &stale[0], "other", "two", None).unwrap());
    assert_eq!(
        save_in(&two, &stale[1], "base_url", "two", None).unwrap(),
        VariableSaved::ChangedElsewhere
    );
    let both = environment(&[("base_url", "one"), ("other", "two")]);
    assert_eq!(loaded(&lab, &dev()).unwrap().document, both);
    assert_eq!(undo(&one, &undoing), VariableUndone::ChangedElsewhere);
    assert_eq!(loaded(&lab, &dev()).unwrap().document, both);
}

#[test]
fn a_card_of_the_branch_before_saves_and_undoes_nothing() {
    let lab = shop();
    let session = opened(&lab);
    let here = chosen(&session, "base_url");
    let undoing = saved(save(&session, "other", "1"));
    let before = files(&lab);
    lab.workspace.git.switch_to(head("feature"));
    let moved = Err(SessionError::BranchMoved);
    for _ in 0..2 {
        let outcome = save_in(&session, &here, "base_url", "new", None);
        assert_eq!(outcome, moved);
        let undone = session.undo_variable(&undoing, &Actor::User);
        assert_eq!(undone, Err(SessionError::BranchMoved));
        assert_eq!(files(&lab), before);
    }
    lab.switch_git_to("main");
    let _undo = saved(save_in(&session, &here, "base_url", "new", None).unwrap());
}

#[test]
fn a_file_that_cannot_be_written_stays_as_it_was() {
    let lab = shop();
    lab.put_local(&dev(), "base_url", "from-a-script");
    let session = opened(&lab);
    let before = files(&lab);
    let events = lab.events().len();
    let refused = StoreError::Permission("/work/shop/pirap/environments/dev.yaml".into());
    let documents = lab.workspace.documents.clone();
    let error = refused.clone();
    lab.workspace
        .documents
        .before_next_write(move || documents.fail_next(error));
    let here = chosen(&session, "base_url");
    let outcome = save_in(&session, &here, "base_url", "new", None);
    assert_eq!(outcome, Err(refused.clone().into()));

    let documents = &lab.workspace.documents;
    documents.refuse_local_changes(Some(refused.clone()));
    let outcome = save_in(&session, &here, "base_url", "new", None);
    assert_eq!(outcome, Err(refused.into()));
    assert_eq!(files(&lab), before);
    assert_eq!(lab.events().len(), events);
    documents.refuse_local_changes(None);
    let _undo = saved(save_in(&session, &here, "base_url", "new", None).unwrap());
}

#[test]
fn a_variable_keeps_its_value_when_the_disk_does_not_answer() {
    let lab = shop();
    let session = opened(&lab);
    let here = chosen(&session, "base_url");
    lab.workspace.documents.fail_next(StoreError::DiskFull);
    let outcome = save_in(&session, &here, "base_url", "new", None);
    assert_eq!(outcome, Err(StoreError::DiskFull.into()));
    assert_eq!(chosen(&session, "base_url").value, plain("d"));
    assert_eq!(chosen(&session, "base_url").problem, None);
    let _undo = saved(save_in(&session, &here, "base_url", "new", None).unwrap());
}

#[test]
fn a_document_that_cannot_be_read_says_so_and_is_not_written() {
    let lab = shop();
    let session = opened(&lab);
    let here = chosen(&session, "base_url");
    let broken = StoreError::Parse {
        file: "environments/dev.yaml".to_owned(),
        line: Some(3),
    };
    let documents = &lab.workspace.documents;
    documents.break_document(&dev(), Some(broken.clone()));
    let outcome = save_in(&session, &here, "base_url", "new", None);
    assert_eq!(outcome, Err(broken.clone().into()));
    assert_eq!(chosen(&session, "base_url").problem, Some(broken));
}

#[test]
fn nothing_is_saved_while_secrets_cannot_be_read() {
    let lab = shop();
    let session = opened(&lab);
    let error = StoreError::Parse {
        file: "environments/staging.secret".to_owned(),
        line: Some(1),
    };
    let documents = &lab.workspace.documents;
    documents.break_private_values(&staging(), Some(error));
    session.refresh();
    let here = chosen(&session, "base_url");
    let outcome = save_in(&session, &here, "base_url", "new", None);
    assert!(matches!(outcome, Err(SessionError::SecretsUnread(_))));
}

#[test]
fn the_screens_are_told_about_a_save() {
    let lab = shop();
    let session = opened(&lab);
    session.edit_variable(&dev(), set("other", "mine")).unwrap();
    lab.take_notices();
    let _undo = saved(save(&session, "base_url", "new"));
    let notices = lab.take_notices();
    for notice in [
        Notice::DocumentsChanged(vec![dev()]),
        Notice::DraftChanged(dev()),
        Notice::HistoryAdded,
    ] {
        assert!(notices.contains(&notice), "{notice:?} in {notices:?}");
    }
}

fn collection_with_a_secret() -> Lab {
    let mut group = group(&[("base_url", "c"), ("old", "1")]);
    group.variables[1].enabled = false;
    group.variables[1].description = "kept".to_owned();
    let lab = Lab::new([(
        orders(),
        with_secret(Document::Collection(group), "partner_key"),
    )]);
    lab.put_secret(&orders(), "partner_key", "hidden-one");
    lab
}

#[test]
fn variables_as_text_never_hold_a_secret_and_come_back_unchanged() {
    let lab = collection_with_a_secret();
    let session = lab.open();
    let text = session.variables_as_text(&orders()).unwrap();
    assert_eq!(text.as_str(), "base_url: c\n# old: 1\npartner_key: ***\n");
    session
        .edit_variables_as_text(&text, text.as_str())
        .unwrap();
    assert_eq!(session.document(&orders()).unwrap().summary.draft, None);

    let typed = "base_url: n\n# old: 1\npartner_key: ***\nadded: 2\n";
    session.edit_variables_as_text(&text, typed).unwrap();
    let late = session.edit_variables_as_text(&text, typed);
    assert_eq!(late, Err(EditError::ChangedMeanwhile.into()));
    let outcome = session.save(&orders(), &Default::default(), &Actor::User);
    assert!(matches!(outcome, Ok(SaveOutcome::Saved { .. })));
    let after = loaded(&lab, &orders()).unwrap();
    assert_eq!(after.secrets[&slot("partner_key")].expose(), "hidden-one");
    let variables = after.document.variables();
    assert!(variables[2].is_secret());
    assert_eq!(variables[1].description, "kept");
    assert_eq!(variables[3], Variable::plain(name("added"), "2"));
}

#[test]
fn a_secret_typed_in_the_text_goes_to_the_secret_file() {
    let lab = collection_with_a_secret();
    lab.put_local(&orders(), "base_url", "script");
    lab.put_local(&orders(), "old", "script");
    let session = lab.open();
    let text = session.variables_as_text(&orders()).unwrap();
    let typed = "base_url: c\n# old: 2\nrenamed: typed-secret\n";
    session.edit_variables_as_text(&text, typed).unwrap();
    session.flush().unwrap();
    let (draft, _) = lab.draft_on_disk("main", &orders()).unwrap();
    assert!(!draft.contains("typed-secret"));
    let outcome = session.save(&orders(), &Default::default(), &Actor::User);
    assert!(matches!(outcome, Ok(SaveOutcome::Saved { .. })));
    let after = loaded(&lab, &orders()).unwrap();
    assert_eq!(after.secrets.len(), 1);
    assert_eq!(after.secrets[&slot("renamed")].expose(), "typed-secret");
    let left: Vec<_> = after.locals.keys().map(ToString::to_string).collect();
    assert_eq!(left, ["base_url"], "only what was typed over is cleared");
    assert!(!lab.history_text().contains("typed-secret"));
}

#[test]
fn the_same_secret_typed_in_the_text_wins_over_a_script() {
    let lab = collection_with_a_secret();
    lab.put_local(&orders(), "partner_key", "script-one");
    let session = lab.open();
    let text = session.variables_as_text(&orders()).unwrap();
    let typed = text.as_str().replace("***", "hidden-one");
    session.edit_variables_as_text(&text, &typed).unwrap();
    let outcome = session.save(&orders(), &Default::default(), &Actor::User);
    assert!(matches!(outcome, Ok(SaveOutcome::Saved { .. })));
    assert!(loaded(&lab, &orders()).unwrap().locals.is_empty());
}

#[test]
fn a_text_that_cannot_be_read_changes_nothing() {
    let lab = collection_with_a_secret();
    let session = lab.open();
    let text = session.variables_as_text(&orders()).unwrap();
    let refused = session.edit_variables_as_text(&text, "base_url: c\nnew: ***");
    let problem = TextProblem {
        line: 2,
        reason: WhyUnreadable::NothingIsHidden,
    };
    assert_eq!(refused, Err(EditError::Text(problem).into()));
    assert_eq!(session.document(&orders()).unwrap().summary.draft, None);
}

fn save_document(session: &WorkspaceSession, path: &DocPath, answers: &Answers) -> SaveOutcome {
    session.save(path, answers, &Actor::User).unwrap()
}

fn asked_about(outcome: SaveOutcome) -> Vec<Finding> {
    match outcome {
        SaveOutcome::NeedsAnswer(findings) => findings,
        other => panic!("it is not asked: {other:?}"),
    }
}

fn add_as_text(session: &WorkspaceSession, line: &str) {
    let text = session.variables_as_text(&orders()).unwrap();
    let typed = format!("{}{line}\n", text.as_str());
    session.edit_variables_as_text(&text, &typed).unwrap();
}

#[test]
fn a_new_name_that_is_secret_elsewhere_is_labelled_however_it_is_added() {
    let edit = |session: &WorkspaceSession, change| {
        session.edit_variable(&orders(), change).unwrap();
    };
    let add = |variable: &str| VariableEdit::Add {
        name: name(variable),
        value: SecretValue::new(PIN),
    };
    let ways: [&dyn Fn(&WorkspaceSession); 6] = [
        &|session| add_as_text(session, "refund_pin: 4711"),
        &|session| add_as_text(session, "# refund_pin: 4711"),
        &|session| edit(session, add("refund_pin")),
        &|session| {
            edit(session, add("fresh"));
            let (from, to) = (name("fresh"), name("refund_pin"));
            edit(session, VariableEdit::Rename { from, to });
        },
        &|session| {
            let place = session.variables_as_text(&orders()).unwrap();
            let landed = session.edit_variable_at(place.place(), add("refund_pin"));
            landed.unwrap();
        },
        &|session| {
            let keep = VariableEdit::KeepScriptValue(name("refund_pin"));
            edit(session, keep);
        },
    ];
    for (index, add) in ways.iter().enumerate() {
        let lab = shop();
        if index == 5 {
            lab.put_local(&orders(), "refund_pin", PIN);
        }
        let session = opened(&lab);
        add(&session);
        session.flush().unwrap();
        let (draft, _) = lab.draft_on_disk("main", &orders()).unwrap();
        assert!(!draft.contains(PIN), "way {index}");
        let outcome = save_document(&session, &orders(), &Answers::default());
        assert!(matches!(outcome, SaveOutcome::Saved { .. }), "way {index}");
        assert!(!text_of(&lab, &orders()).contains(PIN), "way {index}");
        let after = loaded(&lab, &orders()).unwrap();
        assert_eq!(after.secrets[&slot("refund_pin")].expose(), PIN);
        assert!(!lab.history_text().contains(PIN), "way {index}");
    }
}

#[test]
fn a_new_name_is_plain_when_no_other_document_has_it_as_a_secret() {
    let lab = shop();
    let session = opened(&lab);
    add_as_text(&session, "refund_limit: 4711");
    let outcome = save_document(&session, &orders(), &Answers::default());
    assert!(matches!(outcome, SaveOutcome::Saved { .. }));
    assert!(text_of(&lab, &orders()).contains(PIN));
}

#[test]
fn a_label_that_was_taken_off_a_new_name_is_asked_about() {
    let lab = shop();
    let session = opened(&lab);
    add_as_text(&session, "refund_pin: 4711");
    let take_off = VariableEdit::RemoveSecretLabel(name("refund_pin"));
    session.edit_variable(&orders(), take_off).unwrap();
    let outcome = save_document(&session, &orders(), &Answers::default());
    assert_eq!(asked_about(outcome)[0].secret_in, Some(staging()));
}

#[test]
fn a_plain_value_that_stands_under_a_secret_name_is_asked_about_by_the_save() {
    let as_text = |session: &WorkspaceSession| {
        let text = session.variables_as_text(&orders()).unwrap();
        let typed = text.as_str().replace("1234", PIN);
        session.edit_variables_as_text(&text, &typed).unwrap();
    };
    let removed_and_added = |session: &WorkspaceSession| {
        let remove = VariableEdit::Remove(name("refund_pin"));
        session.edit_variable(&orders(), remove).unwrap();
        add_as_text(session, "refund_pin: 4711");
    };
    let edits: [&dyn Fn(&WorkspaceSession); 3] = [
        &as_text,
        &|session| {
            let change = set("refund_pin", PIN);
            session.edit_variable(&orders(), change).unwrap();
        },
        &removed_and_added,
    ];
    let answers = [Answer::KeepSecret, Answer::SaveAsItIs, Answer::NotASecret];
    for (edit, answer) in edits.iter().zip(answers) {
        let lab = shop();
        let standing = Document::Collection(group(&[("refund_pin", "1234")]));
        lab.edit_outside(&orders(), standing);
        let session = opened(&lab);
        let before = files(&lab);
        edit(&session);
        session.flush().unwrap();
        let (draft, _) = lab.draft_on_disk("main", &orders()).unwrap();
        assert!(!draft.contains(PIN));
        let findings = asked_about(save_document(&session, &orders(), &Answers::default()));
        assert_eq!(files(&lab), before);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].secret_in, Some(staging()));
        assert_eq!(findings[0].copy_of, None);
        let answers = Answers::the_same_for(&findings, answer);
        let outcome = save_document(&session, &orders(), &answers);
        assert!(matches!(outcome, SaveOutcome::Saved { .. }));
        let is_secret = answer == Answer::KeepSecret;
        let after = loaded(&lab, &orders()).unwrap();
        assert_eq!(after.secrets.contains_key(&slot("refund_pin")), is_secret);
        assert_eq!(text_of(&lab, &orders()).contains(PIN), !is_secret);
        assert!(!lab.history_text().contains(PIN));
        assert!(!lab.history_text().contains("1234"));

        let other = VariableEdit::Add {
            name: name("other"),
            value: SecretValue::new("x"),
        };
        session.edit_variable(&orders(), other).unwrap();
        let next = save_document(&session, &orders(), &Answers::default());
        let asks_again = matches!(next, SaveOutcome::NeedsAnswer(_));
        assert_eq!(asks_again, answer == Answer::SaveAsItIs, "{answer:?}");
    }
}

#[test]
fn a_file_from_outside_keeps_its_plain_value_until_the_user_answers() {
    let lab = shop();
    let session = opened(&lab);
    let theirs = group(&[
        ("base_url", "c"),
        ("refund_pin", "{{other}}"),
        ("empty", ""),
    ]);
    lab.edit_outside(&orders(), Document::Collection(theirs));
    session.edit_variable(&orders(), set("empty", "1")).unwrap();
    let outcome = save_document(&session, &orders(), &Answers::default());
    assert!(matches!(outcome, SaveOutcome::Saved { .. }), "a reference");

    let theirs = environment(&[("refund_pin", PIN), ("other", "o")]);
    lab.edit_outside(&dev(), theirs.clone());
    let copy =
        session.duplicate_environment(&dev(), &NewName::parse("Copy").unwrap(), &Actor::User);
    assert!(text_of(&lab, &copy.unwrap()).contains(PIN));
    assert_eq!(loaded(&lab, &dev()).unwrap().document, theirs);
    session.edit_variable(&dev(), set("other", "new")).unwrap();
    let findings = asked_about(save_document(&session, &dev(), &Answers::default()));
    assert_eq!(findings[0].secret_in, Some(staging()));
    let _undo = saved(save(&session, "third", "3"));
    assert_eq!(loaded(&lab, &dev()).unwrap().document.variables().len(), 3);
    for active in [None, Some(&dev())] {
        session.switch_environment(active, &Actor::User).unwrap();
    }
    assert!(!lab.history_text().contains(PIN));
}

#[test]
fn an_undo_drops_a_draft_that_says_what_the_file_says() {
    let lab = shop();
    let session = opened(&lab);
    let undoing = saved(save(&session, "base_url", "new"));
    session.edit_variable(&dev(), set("base_url", "d")).unwrap();
    session.flush().unwrap();
    assert_eq!(undo(&session, &undoing), VariableUndone::Undone);
    assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
    assert_eq!(lab.draft_on_disk("main", &dev()), None);
    assert_eq!(
        shown(&session, &dev()),
        pairs(&[("base_url", "d"), ("other", "o")])
    );
}
