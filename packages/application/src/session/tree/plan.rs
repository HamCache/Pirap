use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pirap_domain::tree_order::{is_listed, order_entry, with_placed};
use pirap_domain::{
    AuthData, DocKind, DocPath, Document, FileStem, Group, LocalMap, SecretMap, SecretSlot,
    SecretValue, VarName, Workspace, clash_key,
};

use super::super::environments::set_title;
use super::super::{Entry, NewName, ReadyDocument, SessionError, State};
use super::carry::{Addition, Carrying, Holder, Reading, names_reached};
use super::comparing::Effort;
use super::surroundings::{NestedNames, Surroundings};
use super::{InheritedAuth, MovePreview, Place, TreeError, check_goes_into, check_is_in_the_tree};
use crate::document_fields::{Renames, with_other_names, with_other_names_in};
use crate::ports::{AsRead, ManyChanges, NewContent, NewText, PrivateFiles, PrivateValues};
use crate::save_guard::{Answer, Answers, Cleared, SaveGuard, VariableHome};
use crate::secret_finder::SecretFinder;
use crate::sending::Level;
use crate::variables::Sheet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Task<'a> {
    Move,
    Copy(&'a NewName),
}

#[derive(Clone)]
pub(super) struct Regrouped {
    pub before: Option<Document>,
    pub after: Option<Document>,
}

#[derive(Clone)]
pub(super) struct Relocation {
    pub item: DocPath,
    pub to: DocPath,
    pub renames: BTreeMap<DocPath, Renames>,
    pub groups: BTreeMap<DocPath, Regrouped>,
}

pub(super) struct Plan {
    pub relocation: Relocation,
    pub documents: Vec<DocPath>,
    pub changes: ManyChanges,
    pub told: MovePreview,
    pub holders: BTreeMap<Holder, Holder>,
    pub order_changed: Option<(usize, usize)>,
}

#[derive(Default)]
pub(super) struct Groups {
    before: BTreeMap<DocPath, Option<Arc<ReadyDocument>>>,
    after: BTreeMap<DocPath, Document>,
    secrets: BTreeMap<DocPath, SecretMap>,
    locals: BTreeMap<DocPath, LocalMap>,
    beside: BTreeMap<DocPath, PrivateValues>,
}

impl Groups {
    fn change(
        &mut self,
        state: &State,
        path: &DocPath,
        change: impl FnOnce(&mut Document),
    ) -> Result<(), TreeError> {
        if !self.after.contains_key(path) {
            let ready = match state.documents.get(path) {
                Some(Entry::Ready(ready)) => Some(ready.clone()),
                Some(Entry::Broken(error)) => return Err(error.clone().into()),
                None => None,
            };
            if let Some(left) = state.values_without_a_document.get(path) {
                let left = left.clone()?;
                self.beside.insert(path.clone(), left.as_ref().clone());
            }
            let document = ready
                .as_ref()
                .map_or_else(|| new_group(path), |ready| ready.loaded.document.clone());
            self.before.insert(path.clone(), ready);
            self.after.insert(path.clone(), document);
        }
        if let Some(document) = self.after.get_mut(path) {
            change(document);
        }
        Ok(())
    }

    fn set_order(
        &mut self,
        state: &State,
        group: Option<&DocPath>,
        children: &[DocPath],
    ) -> Result<(), TreeError> {
        let workspace = DocPath::workspace();
        self.change(state, group.unwrap_or(&workspace), |document| {
            if let Some(order) = order_in(document) {
                *order = children.iter().map(order_entry).collect();
            }
        })
    }

    pub(super) fn take_out(
        &mut self,
        state: &State,
        group: Option<&DocPath>,
        item: &DocPath,
    ) -> Result<(), TreeError> {
        if !is_listed(&state.order_of(group), item) {
            return Ok(());
        }
        let gone = clash_key(&order_entry(item));
        let workspace = DocPath::workspace();
        self.change(state, group.unwrap_or(&workspace), |document| {
            if let Some(order) = order_in(document) {
                order.retain(|entry| clash_key(entry) != gone);
            }
        })
    }

    fn add_variables(
        &mut self,
        state: &State,
        home: &DocPath,
        additions: Vec<Addition>,
    ) -> Result<(), TreeError> {
        if additions.is_empty() {
            return Ok(());
        }
        let mut variables = Vec::new();
        for addition in additions {
            let slot = SecretSlot::variable(&addition.name);
            let secret = addition.secret.map(|secret| (slot, secret));
            let local = addition.local.map(|local| (addition.name.clone(), local));
            let secrets = self.secrets.entry(home.clone()).or_default();
            secrets.extend(secret);
            secrets.extend(addition.secret_from_a_script.map(|value| {
                let slot = SecretSlot::for_a_script_value(&addition.name, &value);
                (slot, SecretValue::new(value.text()))
            }));
            let locals = self.locals.entry(home.clone()).or_default();
            locals.extend(local);
            variables.extend(addition.variable);
        }
        self.change(state, home, |document| {
            if let Some(there) = document.variables_mut() {
                there.extend(variables);
            }
        })
    }

    pub(super) fn write_into(
        self,
        changes: &mut ManyChanges,
        finder: &SecretFinder,
    ) -> Result<BTreeMap<DocPath, Regrouped>, TreeError> {
        let Self {
            mut before,
            after,
            mut secrets,
            mut locals,
            mut beside,
        } = self;
        let mut regrouped = BTreeMap::new();
        for (path, document) in after {
            let ready = before.remove(&path).flatten();
            changes
                .as_read
                .extend(ready.as_ref().map(|ready| as_read(&path, ready)));
            changes.writes.push(NewContent {
                path: path.clone(),
                text: written(document.clone(), finder)?,
                secrets: secrets.remove(&path).unwrap_or_default(),
                locals: locals.remove(&path).unwrap_or_default(),
                as_open_as: None,
                beside: beside.remove(&path).unwrap_or_default(),
            });
            let change = Regrouped {
                before: ready.map(|ready| ready.loaded.document.clone()),
                after: Some(document),
            };
            regrouped.insert(path, change);
        }
        Ok(regrouped)
    }
}

fn new_group(path: &DocPath) -> Document {
    match path.kind() {
        DocKind::Workspace => Document::Workspace(Workspace::default()),
        DocKind::Collection => Document::Collection(Group::default()),
        _ => Document::Folder(Group::default()),
    }
}

pub(super) fn order_in(document: &mut Document) -> Option<&mut Vec<String>> {
    match document {
        Document::Workspace(workspace) => Some(&mut workspace.order),
        Document::Collection(group) | Document::Folder(group) => Some(&mut group.order),
        Document::Globals(_) | Document::Request(_) | Document::Environment(_) => None,
    }
}

pub(super) fn as_read(path: &DocPath, ready: &ReadyDocument) -> AsRead {
    AsRead {
        path: path.clone(),
        hash: ready.loaded.hash,
        private: PrivateValues {
            secrets: ready.loaded.secrets.clone(),
            locals: ready.loaded.locals.clone(),
        },
    }
}

pub(super) fn written(document: Document, finder: &SecretFinder) -> Result<NewText, TreeError> {
    let cleared = as_it_was_saved(document, finder)?;
    Ok(NewText::Written(Box::new(cleared)))
}

fn as_it_was_saved(
    document: Document,
    finder: &SecretFinder,
) -> Result<Cleared<Document>, TreeError> {
    let guard = SaveGuard::new(finder);
    let answers = Answers::the_same_for(&guard.inspect(&document), Answer::SaveAsItIs);
    let nothing = SecretMap::new();
    let home = VariableHome {
        is_this_document: true,
        names_in_use: BTreeSet::new(),
        secrets: &nothing,
    };
    let passed = guard.pass(document, &answers, &home);
    let passed = passed.map_err(|_| SessionError::NameLooksSecret)?;
    Ok(passed.document)
}

impl Relocation {
    pub fn target_of(&self, path: &DocPath) -> Option<DocPath> {
        path.moved_with(&self.item, &self.to)
    }

    pub fn is_only_the_order(&self) -> bool {
        self.item == self.to
    }

    pub fn reversed(&self) -> Self {
        let groups = self.groups.iter().map(|(path, change)| {
            let change = Regrouped {
                before: change.after.clone(),
                after: change.before.clone(),
            };
            (path.clone(), change)
        });
        let renames = self.renames.iter().filter_map(|(path, renames)| {
            let back = renames.iter().map(|(old, new)| (new.clone(), old.clone()));
            Some((self.target_of(path)?, back.collect()))
        });
        Self {
            item: self.to.clone(),
            to: self.item.clone(),
            groups: groups.collect(),
            renames: renames.collect(),
        }
    }
}

impl State {
    pub(super) fn documents_of(&self, item: &DocPath) -> Vec<DocPath> {
        let known = self.documents.keys();
        let below = known.filter(|path| *path == item || item.holds(path));
        below.cloned().collect()
    }

    pub(super) fn plan(
        &self,
        task: Task<'_>,
        item: &DocPath,
        place: Option<&Place>,
    ) -> Result<Option<Plan>, TreeError> {
        check_is_in_the_tree(item)?;
        self.check_is_known(item)?;
        let from = item.enclosing_group();
        let into = place.map_or(from.as_ref(), |place| place.into.as_ref());
        check_goes_into(item, into)?;
        if let Some(into) = into {
            self.check_is_known(into)?;
        }
        let siblings = self.children_of(into);
        let before = place.and_then(|place| place.before.as_ref());
        if let Some(before) = before.filter(|before| !siblings.contains(before)) {
            return Err(SessionError::NotOpen(before.clone()).into());
        }
        let to = self.target(task, item, into)?;
        let is_listed_here = is_listed(&self.order_of(from.as_ref()), item);
        let after_the_original = || {
            let at = siblings.iter().position(|one| one == item)?;
            siblings.get(at + 1)
        };
        let before = if place.is_none() {
            after_the_original()
        } else {
            before
        };
        let placed = with_placed(siblings.clone(), &to, before);
        let is_the_same_place = before == Some(item) || placed == siblings;
        if to == *item && is_the_same_place {
            return Ok(None);
        }
        let mut groups = Groups::default();
        if place.is_some() || is_listed_here {
            groups.set_order(self, into, &placed)?;
        }
        if task == Task::Move && to != *item {
            groups.take_out(self, from.as_ref(), item)?;
        }
        let place_in = |list: &[DocPath], path: &DocPath| list.iter().position(|one| one == path);
        let order_changed = place_in(&siblings, item).zip(place_in(&placed, &to));
        self.finish_the_plan(task, (item, &to), groups, order_changed)
            .map(Some)
    }

    pub(super) fn plan_a_move(
        &self,
        item: &DocPath,
        place: &Place,
        name: Option<&NewName>,
    ) -> Result<Option<Plan>, TreeError> {
        let plan = self.plan(Task::Move, item, Some(place))?;
        let into = place.into.as_ref();
        if into != item.enclosing_group().as_ref() {
            let as_it_is = || self.title_in_the_file(item);
            let title = name.map_or_else(as_it_is, |name| name.as_str().to_owned());
            self.check_name_is_free(item.kind(), into, &title, None)?;
        }
        Ok(plan)
    }

    fn check_is_known(&self, path: &DocPath) -> Result<(), TreeError> {
        if self.knows_in_the_tree(path) {
            Ok(())
        } else {
            Err(SessionError::NotOpen(path.clone()).into())
        }
    }

    fn target(
        &self,
        task: Task<'_>,
        item: &DocPath,
        into: Option<&DocPath>,
    ) -> Result<DocPath, TreeError> {
        if task == Task::Move && into == item.enclosing_group().as_ref() {
            return Ok(item.clone());
        }
        let kind = item.kind();
        match task {
            Task::Copy(name) => {
                self.check_name_is_free(kind, into, name.as_str(), None)?;
                self.free_path(kind, into, FileStem::numbered(name.as_str())?)
            }
            Task::Move => {
                let stem = FileStem::parse(item.file_stem())?;
                let numbered = FileStem::numbered(stem.as_str())?;
                self.free_path(kind, into, std::iter::once(stem).chain(numbered))
            }
        }
    }

    fn finish_the_plan(
        &self,
        task: Task<'_>,
        (item, to): (&DocPath, &DocPath),
        mut groups: Groups,
        order_changed: Option<(usize, usize)>,
    ) -> Result<Plan, TreeError> {
        let mut told = MovePreview::default();
        let mut effort = Effort::default();
        let mut renames = BTreeMap::new();
        let mut holders = BTreeMap::new();
        let documents = if to == item {
            Vec::new()
        } else {
            self.documents_of(item)
        };
        let (old, new) = (item.enclosing_group(), to.enclosing_group());
        if let (Some(old), Some(new)) = (&old, &new)
            && old != new
        {
            let through_environments = self.names_nested_in_environments(&mut effort)?;
            let uses = self.outside_names(task, item, &documents, &through_environments);
            let used = uses.values().flat_map(|uses| &uses.names).cloned();
            let (used, through) = (used.collect(), &through_environments);
            let declared = self.names_declared_inside(task, &documents);
            let mut carrying = self.carrying((old, new), &used, through, declared, &mut effort)?;
            renames = settle_all(&mut carrying, &uses, &mut effort, &mut told)?;
            holders = std::mem::take(&mut carrying.holders);
            let home = std::iter::once(new.clone()).chain(new.groups_around());
            let home = home.last().unwrap_or_else(|| new.clone());
            let additions = std::mem::take(&mut carrying.additions);
            groups.add_variables(self, &home, additions)?;
            told.into = Some(home);
            self.tell_what_is_inherited(item, (old, new), &documents, &mut told)?;
        }
        let mut changes = ManyChanges::default();
        let groups = groups.write_into(&mut changes, &self.finder)?;
        let relocation = Relocation {
            item: item.clone(),
            to: to.clone(),
            renames,
            groups,
        };
        for path in &documents {
            let ready = self.expect_ready(path)?;
            if !relocation.groups.contains_key(path) {
                changes.as_read.push(as_read(path, &ready));
            }
            changes
                .writes
                .push(self.content(task, &relocation, path, &ready)?);
        }
        if old != new {
            self.tell_what_differs_after(
                &relocation,
                &documents,
                (&changes, readings_for(task)),
                &mut effort,
                &mut told,
            )?;
        }
        Ok(Plan {
            relocation,
            documents,
            changes,
            told,
            holders,
            order_changed,
        })
    }

    fn content(
        &self,
        task: Task<'_>,
        relocation: &Relocation,
        path: &DocPath,
        ready: &ReadyDocument,
    ) -> Result<NewContent, TreeError> {
        let to = relocation.target_of(path);
        let to = to.ok_or_else(|| TreeError::NotInTheTree(path.clone()))?;
        let nothing = Renames::new();
        let renames = relocation.renames.get(path).unwrap_or(&nothing);
        let saved = &ready.loaded.document;
        let mut document = with_other_names(saved, renames);
        if *path == relocation.item {
            match task {
                Task::Copy(name) => set_title(&mut document, name)?,
                Task::Move if saved.title(path) != document.title(&to) => {
                    set_title(&mut document, &NewName::parse(saved.title(path))?)?;
                }
                Task::Move => {}
            }
        }
        let (secrets, locals) = private_values(task, ready.sheet(), ready);
        let renamed = |text: &str| with_other_names_in(text, renames);
        let secrets = secrets.into_iter().map(|(slot, value)| {
            let changed = slot.is_of_a_field().then(|| renamed(value.expose()));
            let changed = changed.flatten().map(SecretValue::new);
            (slot, changed.unwrap_or(value))
        });
        let locals = locals.into_iter().map(|(name, value)| {
            let changed = renamed(value.text()).map(|text| value.with_text(text));
            (name, changed.unwrap_or(value))
        });
        Ok(NewContent {
            path: to,
            text: if document == *saved {
                NewText::CopyOf(path.clone())
            } else {
                written(document, &self.finder)?
            },
            secrets: secrets.collect(),
            locals: locals.collect(),
            as_open_as: Some(path.clone()),
            beside: PrivateValues::default(),
        })
    }

    fn names_declared_inside(&self, task: Task<'_>, documents: &[DocPath]) -> BTreeSet<VarName> {
        let readings = readings_for(task).iter();
        let levels = readings.flat_map(|reading| {
            let groups = documents.iter();
            let groups = groups.filter(|path| path.kind() != DocKind::Request);
            groups.filter_map(|path| Some(Level::of(path, self.sheet_of(path, *reading)?)))
        });
        Surroundings::of(levels.collect(), None).declared()
    }

    fn outside_names(
        &self,
        task: Task<'_>,
        item: &DocPath,
        documents: &[DocPath],
        through_environments: &NestedNames,
    ) -> BTreeMap<DocPath, Uses> {
        let readings = readings_for(task);
        let drafts = self.drafts.keys().filter(|path| item.holds(path));
        let drafts = drafts.filter(|_| task == Task::Move);
        let all: BTreeSet<&DocPath> = documents.iter().chain(drafts).collect();
        let mut groups_inside: BTreeMap<Vec<DocPath>, Arc<Vec<Surroundings>>> = BTreeMap::new();
        let mut uses = BTreeMap::new();
        for path in all {
            let own = (path.kind() != DocKind::Request).then(|| path.clone());
            let around = own.into_iter().chain(path.groups_around());
            let around: Vec<DocPath> = around
                .filter(|group| group == item || item.holds(group))
                .collect();
            let inside = groups_inside.entry(around.clone()).or_insert_with(|| {
                let inside = readings.iter().map(|reading| {
                    let levels = around.iter().filter_map(|group| {
                        Some(Level::of(group, self.sheet_of(group, *reading)?))
                    });
                    Surroundings::of(levels.collect(), None)
                });
                Arc::new(inside.collect())
            });
            let mut outside = BTreeSet::new();
            let of_this = self.readings_that_differ(path, readings).iter();
            let used: Vec<BTreeSet<VarName>> = of_this
                .map(|reading| {
                    let (mut names, _) = self.names_used_in(path, *reading);
                    names.extend(names_reached(&names, through_environments));
                    names
                })
                .collect();
            for (reading, inner) in inside.iter().enumerate() {
                let names = used.get(reading).or(used.first()).into_iter().flatten();
                outside.extend(names.filter(|name| !inner.has(name)).cloned());
            }
            let uses_of_this = Uses {
                names: outside,
                inside: inside.clone(),
            };
            uses.insert(path.clone(), uses_of_this);
        }
        uses
    }

    fn tell_what_is_inherited(
        &self,
        item: &DocPath,
        (old, new): (&DocPath, &DocPath),
        documents: &[DocPath],
        told: &mut MovePreview,
    ) -> Result<(), TreeError> {
        let around = |group: &DocPath| {
            let groups = std::iter::once(group.clone()).chain(group.groups_around());
            groups.collect::<Vec<_>>()
        };
        let (old, new) = (around(old), around(new));
        let auth_of = |path: &DocPath| -> Option<&AuthData> { self.sheet(path)?.document.auth() };
        let holder = |groups: &[DocPath]| {
            let mut groups = groups.iter();
            groups.find(|group| auth_of(group).is_some()).cloned()
        };
        let inherits = |path: &DocPath| {
            let around = path.groups_around().into_iter();
            let inside = around.filter(|group| group == item || item.holds(group));
            path.kind() == DocKind::Request
                && std::iter::once(path.clone())
                    .chain(inside)
                    .all(|path| auth_of(&path).is_none())
        };
        let (from, to) = (holder(&old), holder(&new));
        if from != to && documents.iter().any(inherits) {
            told.auth = Some(InheritedAuth { from, to });
        }
        let has_scripts = |path: &&DocPath| {
            let document = self.sheet(path).map(|sheet| sheet.document);
            matches!(document, Some(Document::Collection(group) | Document::Folder(group))
                if !group.scripts.is_empty())
        };
        let only_in = |one: &[DocPath], other: &[DocPath]| {
            let groups = one.iter().filter(|group| !other.contains(group));
            groups.filter(has_scripts).cloned().collect()
        };
        told.scripts_that_stop = only_in(&old, &new);
        told.scripts_that_start = only_in(&new, &old);
        let computes = |path: &&DocPath| self.names_used_in(path, Reading::TheScreen).1;
        told.scripts_with_computed_names = documents.iter().filter(computes).cloned().collect();
        Ok(())
    }
}

fn private_values(
    task: Task<'_>,
    sheet: Sheet<'_>,
    ready: &ReadyDocument,
) -> (SecretMap, LocalMap) {
    match task {
        Task::Move => (ready.loaded.secrets.clone(), ready.loaded.locals.clone()),
        Task::Copy(_) => {
            let mut secrets = sheet.secrets_in_use();
            secrets.extend(sheet.field_secrets_in_use());
            secrets.extend(sheet.secrets_from_scripts_in_use());
            (secrets, sheet.locals_in_use())
        }
    }
}

struct Uses {
    names: BTreeSet<VarName>,
    inside: Arc<Vec<Surroundings>>,
}

pub(super) fn readings_for(task: Task<'_>) -> &'static [Reading] {
    match task {
        Task::Move => &[Reading::TheFiles, Reading::TheScreen],
        Task::Copy(_) => &[Reading::TheFiles],
    }
}

fn settle_all(
    carrying: &mut Carrying<'_>,
    uses: &BTreeMap<DocPath, Uses>,
    effort: &mut Effort,
    told: &mut MovePreview,
) -> Result<BTreeMap<DocPath, Renames>, TreeError> {
    let mut all = BTreeMap::new();
    for (path, Uses { names, inside }) in uses {
        let in_the_files = inside.first();
        let inside =
            carrying.inside(|name| in_the_files.is_some_and(|in_the_files| in_the_files.has(name)));
        let mut renames = Renames::new();
        for name in names {
            let new = carrying.settle(inside, name, effort, told)?;
            if new != *name {
                renames.insert(name.clone(), new);
            }
        }
        if !renames.is_empty() {
            all.insert(path.clone(), renames);
        }
    }
    Ok(all)
}

pub(super) fn with_removals(
    changes: ManyChanges,
    documents: &[DocPath],
    stay: &BTreeSet<DocPath>,
) -> ManyChanges {
    let removals = documents.iter().map(|path| {
        let private = if stay.contains(path) {
            PrivateFiles::Keep
        } else {
            PrivateFiles::Remove
        };
        (path.clone(), private)
    });
    ManyChanges {
        removals: removals.collect(),
        ..changes
    }
}
