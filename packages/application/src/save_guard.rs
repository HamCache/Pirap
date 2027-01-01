use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use pirap_domain::{
    ContentHash, DocKind, DocPath, Document, Redactor, SecretMap, SecretSlot, SecretValue, VarName,
    Variable, VariableValue,
};

use pirap_domain::template::{is_only_a_placeholder, placeholders};

use self::naming::name_of_a_part;
use crate::document_fields::{FieldKind, FieldPlace, TextField, text_fields, with_changed_text};
use crate::secret_finder::SecretFinder;

mod naming;

#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct Cleared<T>(T);

impl<T> Cleared<T> {
    fn new(value: T) -> Self {
        Self(value)
    }

    pub fn get(&self) -> &T {
        &self.0
    }

    pub fn into_inner(self) -> T {
        self.0
    }
}

#[cfg(feature = "testing")]
pub fn clear(document: Document) -> Cleared<Document> {
    Cleared::new(document)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Remedy {
    LabelAsSecret,
    MoveToSecretVariable,
    EditByHand,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FindingId {
    pointer: String,
    text: ContentHash,
}

impl fmt::Debug for FindingId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.pointer)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretHolder {
    pub document: DocPath,
    pub variable: VarName,
}

pub struct LabelledSecrets {
    holders: BTreeMap<String, SecretHolder>,
    known: Arc<Redactor>,
    long_enough: OnceCell<Redactor>,
    names_of_others: BTreeMap<VarName, DocPath>,
}

impl LabelledSecrets {
    const SHORTEST_COPY: usize = 6;

    pub fn new(
        finder: &SecretFinder,
        known: Arc<Redactor>,
        secrets: impl IntoIterator<Item = (SecretValue, SecretHolder)>,
    ) -> Self {
        let mut holders = BTreeMap::new();
        for (value, holder) in secrets {
            let text = value.expose();
            if text.len() >= Self::SHORTEST_COPY && !finder.is_not_secret(text) {
                holders.entry(text.to_owned()).or_insert(holder);
            }
        }
        Self {
            holders,
            known,
            long_enough: OnceCell::new(),
            names_of_others: BTreeMap::new(),
        }
    }

    pub fn with_names_of_others(self, names_of_others: BTreeMap<VarName, DocPath>) -> Self {
        Self {
            names_of_others,
            ..self
        }
    }

    fn finds_a_copy_in(&self, text: &str) -> bool {
        let long_enough = || {
            let values: Vec<SecretValue> = self.holders.keys().map(SecretValue::new).collect();
            Redactor::new(&values)
        };
        self.known.finds_a_secret_in(text)
            && (self.long_enough.get_or_init(long_enough)).finds_a_secret_in(text)
    }

    pub(crate) fn lines_with_a_copy(
        &self,
        text: &str,
        before: &str,
    ) -> Vec<(usize, Option<SecretHolder>)> {
        let lines: Vec<&str> = text.lines().collect();
        let over_lines = self.copies_over_lines(&lines);
        let is_in_one_piece = self.finds_a_copy_in(text);
        if over_lines.is_empty() && !is_in_one_piece {
            return Vec::new();
        }
        let lines_before: Vec<&str> = before.lines().collect();
        let over_lines_before = self.copies_over_lines(&lines_before);
        let known: BTreeSet<&str> = lines_before.iter().copied().collect();
        let mut found = Vec::new();
        let mut covered = BTreeSet::new();
        let mut last = None;
        for (index, line) in lines.iter().enumerate() {
            if !self.finds_a_copy_in(line) {
                continue;
            }
            covered.insert(index);
            if known.contains(line) {
                continue;
            }
            if last.is_none_or(|last| last + 1 < index) {
                found.push((index + 1, self.copies_in(line).1.cloned()));
            }
            last = Some(index);
        }
        for (place, holder) in over_lines {
            let is_told = place.clone().any(|index| covered.contains(&index));
            let is_new = || {
                let mut before = over_lines_before.iter();
                !before.any(|(other, _)| lines_before[other.clone()] == lines[place.clone()])
            };
            if !is_told && is_new() {
                found.push((place.start + 1, Some(holder.clone())));
            }
            covered.extend(place);
        }
        let rest = lines_beside(&lines, &covered);
        if self.finds_a_copy_in(&rest) {
            let places = over_lines_before.into_iter().map(|(place, _)| place);
            let alone = |index: &usize| self.finds_a_copy_in(lines_before[*index]);
            let alone = (0..lines_before.len()).filter(alone);
            let covered: BTreeSet<usize> = places.flatten().chain(alone).collect();
            if !self.finds_a_copy_in(&lines_beside(&lines_before, &covered)) {
                found.push((1, self.copies_in(&rest).1.cloned()));
            }
        }
        found.sort_by_key(|(line, _)| *line);
        found
    }

    fn copies_over_lines(&self, lines: &[&str]) -> Vec<(Range<usize>, &SecretHolder)> {
        let mut found = Vec::new();
        for (value, holder) in &self.holders {
            let value: Vec<&str> = value.trim().lines().map(str::trim).collect();
            let [first, middle @ .., last] = value.as_slice() else {
                continue;
            };
            for (start, place) in lines.windows(value.len()).enumerate() {
                let inner = &place[1..place.len() - 1];
                if place[0].trim_end().ends_with(first)
                    && place[place.len() - 1].trim_start().starts_with(last)
                    && inner
                        .iter()
                        .map(|line| line.trim())
                        .eq(middle.iter().copied())
                {
                    found.push((start..start + value.len(), holder));
                }
            }
        }
        found
    }

    fn copies_in(&self, text: &str) -> (Vec<Range<usize>>, Option<&SecretHolder>) {
        if !self.finds_a_copy_in(text) {
            return (Vec::new(), None);
        }
        let copies: Vec<(Range<usize>, &SecretHolder)> = self
            .holders
            .iter()
            .flat_map(|(value, holder)| {
                let found = text.match_indices(value.as_str());
                found.map(move |(start, _)| (start..start + value.len(), holder))
            })
            .collect();
        let holder = copies.first().map(|(_, holder)| *holder);
        let parts = merged(copies.into_iter().map(|(part, _)| part).collect());
        let mut rest = text.to_owned();
        for part in parts.iter().rev() {
            rest.replace_range(part.clone(), " ");
        }
        if self.finds_a_copy_in(&rest) {
            let whole = 0..text.len();
            return (vec![whole], holder);
        }
        (parts, holder)
    }
}

fn lines_beside(lines: &[&str], covered: &BTreeSet<usize>) -> String {
    let rest = lines.iter().enumerate();
    let rest = rest.map(|(index, line)| if covered.contains(&index) { "" } else { line });
    rest.collect::<Vec<_>>().join("\n")
}

fn merged(mut parts: Vec<Range<usize>>) -> Vec<Range<usize>> {
    parts.sort_unstable_by_key(|part| (part.start, part.end));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(parts.len());
    for part in parts {
        match merged.last_mut() {
            Some(last) if part.start < last.end => last.end = last.end.max(part.end),
            Some(_) | None => merged.push(part),
        }
    }
    merged
}

#[derive(Clone, PartialEq, Eq)]
pub struct Finding {
    pub id: FindingId,
    pub place: FieldPlace,
    pub remedy: Remedy,
    pub line: usize,
    pub copy_of: Option<SecretHolder>,
    pub secret_in: Option<DocPath>,
    field: TextField,
    parts: Vec<Range<usize>>,
}

impl fmt::Debug for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Finding")
            .field("id", &self.id)
            .field("remedy", &self.remedy)
            .field("line", &self.line)
            .finish_non_exhaustive()
    }
}

impl Finding {
    pub fn text(&self) -> SecretValue {
        SecretValue::new(&self.field.text)
    }

    pub fn pointer(&self) -> &str {
        &self.id.pointer
    }

    pub fn credentials(&self) -> Vec<SecretValue> {
        self.texts().map(SecretValue::new).collect()
    }

    pub fn masked_lines(&self, mask: &str) -> Vec<(usize, String)> {
        let lines = self.field.text.split_inclusive('\n');
        let mut start = 0;
        let mut masked = Vec::new();
        for (index, line) in lines.enumerate() {
            let line_start = start;
            start += line.len();
            let line = line.trim_end_matches(['\n', '\r']);
            let end = line_start + line.len();
            let mut shown = String::new();
            let mut done = line_start;
            let mut is_touched = false;
            for part in &self.parts {
                if part.start >= end || part.end <= done {
                    continue;
                }
                is_touched = true;
                shown.push_str(&self.field.text[done..part.start.max(done)]);
                shown.push_str(mask);
                done = part.end.min(end);
            }
            if is_touched {
                shown.push_str(&self.field.text[done..end]);
                masked.push((index + 1, shown));
            }
        }
        masked
    }

    fn texts(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().map(|part| &self.field.text[part.clone()])
    }

    fn hashes(&self) -> impl Iterator<Item = ContentHash> {
        self.texts().map(|text| ContentHash::of(text.as_bytes()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Answer {
    KeepSecret,
    SaveAsItIs,
    NotASecret,
}

#[derive(Debug, Clone, Default)]
pub struct Answers {
    given: BTreeMap<FindingId, Answer>,
    in_the_saved_file: BTreeSet<ContentHash>,
}

impl Answers {
    pub fn the_same_for(findings: &[Finding], answer: Answer) -> Self {
        findings.iter().fold(Self::default(), |answers, finding| {
            answers.with(finding, answer)
        })
    }

    pub fn with(mut self, finding: &Finding, answer: Answer) -> Self {
        self.given.insert(finding.id.clone(), answer);
        self
    }

    pub fn keeping_what_is_saved(mut self, guard: SaveGuard<'_>, saved: &Document) -> Self {
        self.in_the_saved_file
            .extend(guard.inspect(saved).iter().flat_map(Finding::hashes));
        self
    }

    fn to(&self, finding: &Finding) -> Option<Answer> {
        self.given.get(&finding.id).copied().or_else(|| {
            finding
                .hashes()
                .all(|hash| self.in_the_saved_file.contains(&hash))
                .then_some(Answer::SaveAsItIs)
        })
    }
}

#[derive(Debug, Clone)]
pub struct VariableHome<'a> {
    pub is_this_document: bool,
    pub names_in_use: BTreeSet<VarName>,
    pub secrets: &'a SecretMap,
}

pub fn variable_home(path: &DocPath) -> DocPath {
    match path.kind() {
        DocKind::Workspace | DocKind::Nft | DocKind::LoadTest => DocPath::globals(),
        DocKind::Globals | DocKind::Collection | DocKind::Folder | DocKind::Environment => {
            path.clone()
        }
        DocKind::Request | DocKind::Flow | DocKind::Layout => outermost_group(path),
    }
}

fn outermost_group(path: &DocPath) -> DocPath {
    let mut home = path.clone();
    while let Some(above) = home.enclosing_group() {
        home = above;
    }
    let flow = home
        .as_str()
        .rsplit_once('/')
        .and_then(|(directory, _)| format!("{directory}/flow.yaml").parse().ok());
    match home.kind() {
        DocKind::Collection => home,
        _ => flow.unwrap_or_else(DocPath::globals),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Passed {
    pub document: Cleared<Document>,
    pub secrets: SecretMap,
    pub for_the_home: Vec<(VarName, SecretValue)>,
    pub moved_to: Vec<VarName>,
    pub labelled: Vec<VarName>,
    pub not_secret: BTreeSet<ContentHash>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Unanswered(Vec<Finding>),
    CannotMove(Vec<Finding>),
    TwoVariablesShareAName(VarName),
}

#[derive(Clone, Copy)]
pub struct SaveGuard<'a> {
    finder: &'a SecretFinder,
    labelled: Option<&'a LabelledSecrets>,
}

impl<'a> SaveGuard<'a> {
    pub fn new(finder: &'a SecretFinder) -> Self {
        Self {
            finder,
            labelled: None,
        }
    }

    pub fn with_labelled(self, labelled: &'a LabelledSecrets) -> Self {
        Self {
            labelled: Some(labelled),
            ..self
        }
    }

    pub fn inspect(self, document: &Document) -> Vec<Finding> {
        text_fields(document)
            .into_iter()
            .filter(|field| field.kind != FieldKind::Choice)
            .filter_map(|field| {
                let (copies, holder) = self
                    .labelled
                    .map(|labelled| labelled.copies_in(&field.text))
                    .unwrap_or_default();
                let mut parts = self.finder.parts(field.hint.as_deref(), &field.text);
                if !copies.is_empty() {
                    parts.extend(copies);
                    parts = merged(parts);
                }
                let secret_in = self.where_its_name_is_secret(&field);
                if secret_in.is_some() && parts.is_empty() {
                    let whole = 0..field.text.len();
                    parts.push(whole);
                }
                let first = parts.first()?;
                Some(Finding {
                    id: FindingId {
                        pointer: field.pointer.clone(),
                        text: ContentHash::of(field.text.as_bytes()),
                    },
                    place: field.place.clone(),
                    remedy: match field.kind {
                        FieldKind::VariableValue => Remedy::LabelAsSecret,
                        FieldKind::AcceptsVariables => Remedy::MoveToSecretVariable,
                        FieldKind::VariableName | FieldKind::Choice | FieldKind::Prose => {
                            Remedy::EditByHand
                        }
                    },
                    line: field.text[..first.start].matches('\n').count() + 1,
                    copy_of: holder.cloned(),
                    secret_in,
                    field,
                    parts,
                })
            })
            .collect()
    }

    fn where_its_name_is_secret(self, field: &TextField) -> Option<DocPath> {
        let name = field.variable_with_a_value()?;
        let document = self.labelled?.names_of_others.get(&name)?;
        let is_answered = self.finder.is_not_secret(&field.text)
            || self
                .finder
                .was_marked_not_secret(name.as_str(), &field.text);
        let has_nothing_to_hide = is_only_a_placeholder(&field.text) || is_answered;
        (!has_nothing_to_hide).then(|| document.clone())
    }

    pub fn answer_without_asking(self, document: &Document, saved: Option<&Document>) -> Answers {
        let kept = saved.map_or_else(Answers::default, |saved| {
            Answers::default().keeping_what_is_saved(self, saved)
        });
        self.inspect(document)
            .iter()
            .filter(|finding| kept.to(finding).is_none())
            .fold(kept.clone(), |answers, finding| {
                answers.with(finding, Answer::KeepSecret)
            })
    }

    pub fn names_of_the_moves(
        findings: &[Finding],
        home: &VariableHome<'_>,
    ) -> Vec<Vec<VarName>> {
        let mut moves = Moves::new(home);
        findings
            .iter()
            .map(|finding| {
                if finding.remedy == Remedy::MoveToSecretVariable {
                    let _ = moves.text_without(finding);
                }
                std::mem::take(&mut moves.in_order)
            })
            .collect()
    }

    pub fn pass(
        self,
        document: Document,
        answers: &Answers,
        home: &VariableHome<'_>,
    ) -> Result<Passed, Refusal> {
        let findings = self.inspect(&document);
        let (answered, unanswered): (Vec<_>, Vec<_>) = findings
            .into_iter()
            .map(|finding| (answers.to(&finding), finding))
            .partition(|(answer, _)| answer.is_some());
        if !unanswered.is_empty() {
            let findings = unanswered.into_iter().map(|(_, finding)| finding);
            return Err(Refusal::Unanswered(findings.collect()));
        }
        let with_answer = |wanted: Answer| {
            answered
                .iter()
                .filter(move |(answer, _)| *answer == Some(wanted))
                .map(|(_, finding)| finding)
        };
        let by_hand: Vec<Finding> = with_answer(Answer::KeepSecret)
            .filter(|finding| finding.remedy == Remedy::EditByHand)
            .cloned()
            .collect();
        if !by_hand.is_empty() {
            return Err(Refusal::CannotMove(by_hand));
        }

        let mut moves = Moves::new(home);
        let mut texts = BTreeMap::new();
        let mut labels = BTreeSet::new();
        for finding in with_answer(Answer::KeepSecret) {
            match finding.remedy {
                Remedy::LabelAsSecret => {
                    labels.insert(finding.field.pointer.clone());
                }
                Remedy::MoveToSecretVariable => {
                    texts.insert(finding.field.pointer.clone(), moves.text_without(finding));
                }
                Remedy::EditByHand => {}
            }
        }
        let mut document = with_changed_text(&document, |field| texts.get(&field.pointer).cloned());
        let labelled = label(&mut document, &labels)?;
        let mut secrets: SecretMap = labelled
            .iter()
            .map(|(name, value)| (SecretSlot::variable(name), value.clone()))
            .collect();
        let moved_to = moves.names_used.iter().cloned().collect();
        let mut for_the_home = Vec::new();
        match document.variables_mut() {
            Some(variables) if home.is_this_document => {
                for name in &moves.names_used {
                    if !variables.iter().any(|variable| variable.name == *name) {
                        variables.push(Variable::secret(name.clone()));
                    }
                }
                secrets.extend(
                    (moves.values.iter())
                        .map(|(name, value)| (SecretSlot::variable(name), value.clone())),
                );
            }
            Some(_) | None => for_the_home = moves.values.into_iter().collect(),
        }
        Ok(Passed {
            document: Cleared::new(document),
            secrets,
            for_the_home,
            moved_to,
            labelled: labelled.into_iter().map(|(name, _)| name).collect(),
            not_secret: with_answer(Answer::NotASecret)
                .flat_map(Finding::hashes)
                .collect(),
        })
    }
}

fn label(
    document: &mut Document,
    pointers: &BTreeSet<String>,
) -> Result<Vec<(VarName, SecretValue)>, Refusal> {
    let Some(variables) = document.variables_mut() else {
        return Ok(Vec::new());
    };
    let mut labelled = Vec::new();
    for index in 0..variables.len() {
        if !pointers.contains(&format!("/variables/{index}/value")) {
            continue;
        }
        let name = variables[index].name.clone();
        if variables.iter().filter(|other| other.name == name).count() > 1 {
            return Err(Refusal::TwoVariablesShareAName(name));
        }
        let value = std::mem::replace(&mut variables[index].value, VariableValue::Secret);
        if let VariableValue::Plain(text) = value {
            labelled.push((name, SecretValue::new(text)));
        }
    }
    Ok(labelled)
}

struct Moves<'a> {
    home: &'a VariableHome<'a>,
    values: BTreeMap<VarName, SecretValue>,
    names_used: BTreeSet<VarName>,
    in_order: Vec<VarName>,
}

impl<'a> Moves<'a> {
    fn new(home: &'a VariableHome<'a>) -> Self {
        Self {
            home,
            values: BTreeMap::new(),
            names_used: BTreeSet::new(),
            in_order: Vec::new(),
        }
    }

    fn text_without(&mut self, finding: &Finding) -> String {
        let text = &finding.field.text;
        let mut changed = String::with_capacity(text.len());
        let mut done = 0;
        for part in &finding.parts {
            let wanted = name_of_a_part(&finding.field, part.start);
            for piece in pieces_beside_variables(text, part) {
                let name = self.name_for(&wanted, &SecretValue::new(&text[piece.clone()]));
                changed.push_str(&text[done..piece.start]);
                changed.push_str(&format!("{{{{{name}}}}}"));
                done = piece.end;
            }
        }
        changed.push_str(&text[done..]);
        changed
    }

    fn name_for(&mut self, wanted: &VarName, value: &SecretValue) -> VarName {
        let numbered = (2_u32..).filter_map(|n| VarName::parse(&format!("{wanted}_{n}")).ok());
        let stored = self.home.secrets.keys().filter_map(SecretSlot::as_variable);
        let name = std::iter::once(wanted.clone())
            .chain(self.values.keys().cloned())
            .chain(stored)
            .find(|name| self.holds(name, value))
            .or_else(|| {
                std::iter::once(wanted.clone())
                    .chain(numbered)
                    .find(|name| self.is_free(name))
            })
            .expect("numbers never run out before names do");
        self.values.insert(name.clone(), value.clone());
        self.names_used.insert(name.clone());
        self.in_order.push(name.clone());
        name
    }

    fn is_free(&self, name: &VarName) -> bool {
        !self.home.names_in_use.contains(name)
            && !self.values.contains_key(name)
            && !self.home.secrets.contains_key(&SecretSlot::variable(name))
    }

    fn holds(&self, name: &VarName, value: &SecretValue) -> bool {
        let stored = self.home.secrets.get(&SecretSlot::variable(name));
        !self.home.names_in_use.contains(name) && self.values.get(name).or(stored) == Some(value)
    }
}

fn pieces_beside_variables(text: &str, part: &Range<usize>) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut start = part.start;
    for variable in placeholders(&text[part.clone()]) {
        pieces.push(start..part.start + variable.range.start);
        start = part.start + variable.range.end;
    }
    pieces.push(start..part.end);
    let has_letters = |piece: &Range<usize>| text[piece.clone()].contains(char::is_alphanumeric);
    let some_have_letters = pieces.iter().any(has_letters);
    pieces.retain(|piece| !piece.is_empty() && (has_letters(piece) || !some_have_letters));
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIN: &str = "ab1c\ncd2e\nef3g";

    fn labelled() -> LabelledSecrets {
        let secrets = [
            ("token", "hunter2-long"),
            ("pin", PIN),
            ("key", "ab1c\na-long-line\nef3g"),
        ];
        let secrets = secrets.map(|(name, value)| {
            let holder = SecretHolder {
                document: DocPath::globals(),
                variable: VarName::parse(name).unwrap(),
            };
            (SecretValue::new(value), holder)
        });
        let values: Vec<_> = secrets.iter().map(|(value, _)| value.clone()).collect();
        let known = Arc::new(Redactor::new(&values));
        LabelledSecrets::new(&SecretFinder::default(), known, secrets)
    }

    fn found(text: &str, before: &str) -> Vec<(usize, String)> {
        let found = labelled().lines_with_a_copy(text, before).into_iter();
        found
            .map(|(line, holder)| {
                let holder = holder.map(|holder| holder.variable.to_string());
                (line, holder.unwrap_or_default())
            })
            .collect()
    }

    #[test]
    fn a_secret_of_several_short_lines_is_found_beside_a_known_copy() {
        let pin = |line| vec![(line, "pin".to_owned())];
        for before in ["old\n", "old hunter2-long\n"] {
            let now = |added: &str| format!("{before}{added}");
            assert_eq!(found(&now(PIN), before), pin(2));
            assert_eq!(
                found(&now("a = \"ab1c\r\n  cd2e\r\n  ef3g\"\n"), before),
                pin(2)
            );
            assert_eq!(found(&now("ab1c\ncd2e\n"), before), []);
            assert_eq!(found(&now("ab1c\nother\nef3g\n"), before), []);
            assert_eq!(found(&now("ab1c\ncd2e\nother\n"), before), []);
            let both = now(&format!("x\n{PIN}\nhunter2-long!\n"));
            assert_eq!(
                found(&both, before),
                [(3, "pin".to_owned()), (6, "token".to_owned())]
            );
        }
    }

    #[test]
    fn a_copy_with_a_line_that_is_found_alone_is_told_once() {
        let text = "ab1c\na-long-line\nef3g\n";
        assert_eq!(found(text, ""), [(2, String::new())]);
    }

    #[test]
    fn a_copy_over_several_lines_that_was_there_before_is_not_new() {
        let before = format!("{PIN}\nend\n");
        assert_eq!(found(&format!("start\n{before}"), &before), []);
        let changed = format!("start\n{before}pin: {PIN}\n");
        assert_eq!(found(&changed, &before), [(6, "pin".to_owned())]);
    }

    #[test]
    fn a_copy_over_lines_that_is_encoded_in_part_is_found_beside_known_copies() {
        let encoded = "%61b1c\ncd2e\nef3g\n";
        for before in ["", "hunter2-long\n", &format!("{PIN}\n")] {
            let now = format!("{before}{encoded}");
            assert_eq!(found(&now, before), [(1, String::new())], "{before}");
            assert_eq!(found(&now, &now), []);
        }
    }
}
