use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pirap_domain::request::{AuthKind, ProxyChoice};
use pirap_domain::{
    Carried, CertificateId, CertificateKind, CertificateOfARow, CertificateRow, DocKind, DocPath,
    Document, Group, SecretSlot, SecretValue, VarName, Variable,
};

use super::{AuthAbove, SessionError, State, WorkspaceSession};
use crate::ports::{Certificate, CertificateFiles, CertificatePaths, ExternalFileError};
use crate::sending::{
    FileUse, FilesHere, RowCertificate, SendProblem, last_of_each_name, lower, names_of,
    names_with_a_value,
};
use crate::variables::Sheet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificatePart {
    Certificate,
    Key,
    Pfx,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GroupCounts {
    pub requests: usize,
    pub folders: usize,
    pub environments: usize,
    pub variables: usize,
    pub requests_with_its_auth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderAbove {
    pub path: DocPath,
    pub title: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProxyAbove {
    pub path: DocPath,
    pub title: String,
    pub proxy: ProxyChoice,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    pub value: String,
    pub path: DocPath,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewRequestPresets {
    pub method: Option<Preset>,
    pub url: Option<Preset>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AroundGroup {
    pub names_beside: BTreeSet<String>,
    pub names: BTreeSet<VarName>,
    pub counts: GroupCounts,
    pub auth_above: Option<AuthAbove>,
    pub proxy_above: Option<ProxyAbove>,
    pub presets_above: NewRequestPresets,
    pub headers_above: Vec<HeaderAbove>,
    pub covered_by_the_environment: BTreeSet<VarName>,
    pub environment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretPlace {
    Variable(VarName),
    Auth,
    Proxy,
    Certificate { id: CertificateId, host: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretOfACollection {
    pub path: DocPath,
    pub title: String,
    pub slot: SecretSlot,
    pub place: SecretPlace,
    pub is_here: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowFiles {
    pub id: CertificateId,
    pub files: Option<CertificateFiles>,
    pub are_here: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "the files of the row are still remembered"]
pub struct GoneRow {
    collection: DocPath,
    row: CertificateId,
}

fn row_ids(document: &Document) -> BTreeSet<CertificateId> {
    let Document::Collection(group) = document else {
        return BTreeSet::new();
    };
    let rows = group.client_certificates.iter();
    rows.map(|row| row.id.clone()).collect()
}

fn with_a_part(
    before: Option<CertificateFiles>,
    part: CertificatePart,
    chosen: String,
) -> CertificateFiles {
    let (certificate, key) = match before {
        Some(CertificateFiles::Pem { certificate, key }) => (certificate, key),
        Some(CertificateFiles::Pfx(_)) | None => Default::default(),
    };
    match part {
        CertificatePart::Certificate => CertificateFiles::Pem {
            certificate: chosen,
            key,
        },
        CertificatePart::Key => CertificateFiles::Pem {
            certificate,
            key: chosen,
        },
        CertificatePart::Pfx => CertificateFiles::Pfx(chosen),
    }
}

fn files_of<'a>(paths: &'a CertificatePaths, row: &CertificateRow) -> Option<&'a CertificateFiles> {
    paths.get(&row.id).filter(|files| match files {
        CertificateFiles::Pem { .. } => row.kind == CertificateKind::Pem,
        CertificateFiles::Pfx(_) => row.kind == CertificateKind::Pfx,
    })
}

fn place_of(group: &Group, slot: &SecretSlot) -> SecretPlace {
    let mut rows = group.client_certificates.iter();
    let row = rows.find(|row| SecretSlot::certificate_of_a_row(&row.id) == *slot);
    match row {
        Some(row) => SecretPlace::Certificate {
            id: row.id.clone(),
            host: row.host.clone(),
        },
        None if *slot == SecretSlot::proxy_password() => SecretPlace::Proxy,
        None => SecretPlace::Auth,
    }
}

fn secrets_of(sheet: Sheet<'_>) -> Vec<(SecretSlot, SecretPlace, bool)> {
    let Some(group) = sheet.document.group() else {
        return Vec::new();
    };
    let is_kept =
        |value: Option<&SecretValue>| value.is_some_and(|value| !value.expose().is_empty());
    let variables = group
        .variables
        .iter()
        .filter(|variable| variable.is_secret());
    let variables = variables.map(|Variable { name, .. }| {
        let place = SecretPlace::Variable(name.clone());
        let is_here = is_kept(sheet.secret(name)) || sheet.script_text(name).is_some();
        (SecretSlot::variable(name), place, is_here)
    });
    let fields = sheet.document.secret_fields().into_iter();
    let own = fields.filter(|field| !field.is_filled_by_a_variable());
    let fields = own.map(|field| {
        let is_here = field.is_typed() || is_kept(sheet.field_secret(&field.slot));
        let place = place_of(group, &field.slot);
        (field.slot, place, is_here)
    });
    variables.chain(fields).collect()
}

impl State {
    fn all_documents(&self) -> BTreeSet<&DocPath> {
        self.documents.keys().chain(self.drafts.keys()).collect()
    }

    fn documents_in(&self, group: &DocPath) -> Vec<DocPath> {
        let inside = self.all_documents().into_iter();
        inside.filter(|path| group.holds(path)).cloned().collect()
    }

    fn uses_the_auth_of(&self, request: &DocPath, group: &DocPath) -> bool {
        let has_auth = |path: &DocPath| {
            let sheet = self.sheet(path);
            sheet.is_some_and(|sheet| sheet.document.auth().is_some())
        };
        let from = std::iter::once(request.clone()).chain(request.groups_around());
        let mut up_to_the_group = from.take_while(|path| path != group);
        !up_to_the_group.any(|path| has_auth(&path))
    }

    fn counts_of(&self, path: &DocPath, group: &Group) -> GroupCounts {
        let inside = self.documents_in(path);
        let of_kind = |kind: DocKind| inside.iter().filter(move |path| path.kind() == kind);
        let with_its_auth =
            of_kind(DocKind::Request).filter(|request| self.uses_the_auth_of(request, path));
        let all = self.all_documents().into_iter();
        let environments = all.filter(|path| path.kind() == DocKind::Environment);
        GroupCounts {
            requests: of_kind(DocKind::Request).count(),
            folders: of_kind(DocKind::Folder).count(),
            environments: environments.count(),
            variables: group.variables.len(),
            requests_with_its_auth: with_its_auth.count(),
        }
    }

    fn headers_above(&self, path: &DocPath, group: &Group) -> Vec<HeaderAbove> {
        let mut nearer: BTreeSet<String> = names_of(&group.headers).collect();
        let mut above = Vec::new();
        for from in path.groups_around() {
            let sheet = self.sheet(&from);
            let Some(group) = sheet.and_then(|sheet| sheet.document.group()) else {
                continue;
            };
            let rows = last_of_each_name(&group.headers).into_iter();
            let named = rows.filter(|row| !row.name.trim().is_empty());
            let sent = named.filter(|row| !nearer.contains(&lower(&row.name)));
            above.extend(sent.map(|row| HeaderAbove {
                path: from.clone(),
                title: self.title_of(&from),
                name: row.name.trim().to_owned(),
            }));
            nearer.extend(names_of(&group.headers));
        }
        above
    }

    fn auth_above(&self, path: &DocPath) -> Option<AuthAbove> {
        let mut above = path.groups_around().into_iter();
        let nearest = above.find_map(|path| {
            let auth = self.sheet(&path)?.document.auth()?.clone();
            let title = self.title_of(&path);
            Some(AuthAbove { path, title, auth })
        });
        nearest.filter(|above| AuthKind::of(&above.auth) != Ok(AuthKind::None))
    }

    fn proxy_above(&self, path: &DocPath) -> Option<ProxyAbove> {
        path.groups_around().into_iter().find_map(|path| {
            let proxy = self.sheet(&path)?.document.group()?.proxy.clone();
            let title = self.title_of(&path);
            (!proxy.is_inherited()).then_some(ProxyAbove { path, title, proxy })
        })
    }

    pub(super) fn presets_from(&self, nearest_first: Vec<DocPath>) -> NewRequestPresets {
        let mut found = NewRequestPresets::default();
        for path in nearest_first {
            let saved = self.ready(&path);
            let Some(group) = saved.and_then(|ready| ready.loaded.document.group()) else {
                continue;
            };
            let preset = |value: &String| Preset {
                value: value.clone(),
                path: path.clone(),
                title: self.title_of(&path),
            };
            let method = group.presets.method.as_ref();
            let method = method.filter(|method| !method.trim().is_empty());
            found.method = found.method.or_else(|| method.map(preset));
            found.url = found.url.or_else(|| group.presets.url.as_ref().map(preset));
        }
        found
    }

    fn covered_by_the_environment(&self, group: &Group) -> BTreeSet<VarName> {
        let environment = self.active_environment();
        let Some(sheet) = environment.and_then(|path| self.sheet(path)) else {
            return BTreeSet::new();
        };
        let names = group.variables.iter().map(|variable| &variable.name);
        let covered = names.filter(|name| {
            let there = sheet
                .effective(name)
                .is_some_and(|variable| variable.enabled);
            there || sheet.script_text(name).is_some()
        });
        covered.cloned().collect()
    }
}

impl WorkspaceSession {
    pub fn group(&self, path: &DocPath) -> Option<Group> {
        let state = self.state();
        state.sheet(path)?.document.group().cloned()
    }

    pub fn edit_group(
        &self,
        path: &DocPath,
        change: impl FnOnce(&mut Group),
    ) -> Result<(), SessionError> {
        self.edit_document(path, |document| {
            if let Some(group) = document.group_mut() {
                change(group);
            }
        })
    }

    pub fn presets_for_new_requests(&self, group: &DocPath) -> NewRequestPresets {
        let mut nearest_first = vec![group.clone()];
        nearest_first.extend(group.groups_around());
        self.state().presets_from(nearest_first)
    }

    pub fn around_group(&self, path: &DocPath) -> Option<AroundGroup> {
        let state = self.state();
        let group = state.sheet(path)?.document.group()?;
        let environment = state.active_environment();
        let names = state.on_screen(path).map(|all| names_with_a_value(&all));
        Some(AroundGroup {
            names_beside: state.names_beside(path),
            names: names.unwrap_or_default(),
            counts: state.counts_of(path, group),
            auth_above: state.auth_above(path),
            proxy_above: state.proxy_above(path),
            presets_above: state.presets_from(path.groups_around()),
            headers_above: state.headers_above(path, group),
            covered_by_the_environment: state.covered_by_the_environment(group),
            environment: environment.map(|path| state.title_of(path)),
        })
    }

    pub fn secrets_of_a_collection(&self, collection: &DocPath) -> Vec<SecretOfACollection> {
        let state = self.state();
        let inside = state.documents_in(collection).into_iter();
        let groups = std::iter::once(collection.clone())
            .chain(inside.filter(|path| path.kind() == DocKind::Folder));
        let of_a_group = |path: DocPath| {
            let secrets = state.sheet(&path).map(secrets_of).unwrap_or_default();
            let title = state.title_of(&path);
            let rows = secrets.into_iter();
            rows.map(move |(slot, place, is_here)| SecretOfACollection {
                path: path.clone(),
                title: title.clone(),
                slot,
                place,
                is_here,
            })
        };
        groups.flat_map(of_a_group).collect()
    }

    pub fn certificate_files(&self, collection: &DocPath) -> Result<Vec<RowFiles>, SessionError> {
        let Some(group) = self.group(collection) else {
            return Err(SessionError::NotOpen(collection.clone()));
        };
        let paths = self.documents.load_certificates(collection)?;
        let rows = group.client_certificates.iter();
        let files = rows.map(|row| {
            let files = files_of(&paths, row);
            RowFiles {
                id: row.id.clone(),
                files: files.cloned(),
                are_here: files.is_some_and(|files| self.files_of_a_row(files).is_ok()),
            }
        });
        Ok(files.collect())
    }

    pub fn add_certificate_row(
        &self,
        collection: &DocPath,
        kind: CertificateKind,
    ) -> Result<CertificateId, SessionError> {
        let id = CertificateId::from(self.app.ids.next_id(self.app.clock.now()));
        let row = CertificateRow::new(id.clone(), kind);
        self.change_certificate_rows(collection, |rows| rows.push(row))?;
        Ok(id)
    }

    pub fn move_certificate_row(
        &self,
        collection: &DocPath,
        row: &CertificateId,
        to: usize,
    ) -> Result<(), SessionError> {
        self.change_certificate_rows(collection, |rows| {
            if let Some(from) = rows.iter().position(|one| one.id == *row) {
                let moved = rows.remove(from);
                rows.insert(to.min(rows.len()), moved);
            }
        })
    }

    pub fn remove_certificate_row(
        &self,
        collection: &DocPath,
        row: &CertificateId,
    ) -> Result<(), SessionError> {
        match self.take_out_certificate_row(collection, row)? {
            Some(gone) => self.forget_the_files_of(&gone),
            None => Ok(()),
        }
    }

    pub fn take_out_certificate_row(
        &self,
        collection: &DocPath,
        row: &CertificateId,
    ) -> Result<Option<GoneRow>, SessionError> {
        self.change_certificate_rows(collection, |rows| rows.retain(|one| one.id != *row))?;
        let gone = GoneRow {
            collection: collection.clone(),
            row: row.clone(),
        };
        Ok(Some(gone).filter(|gone| !self.can_come_back(gone)))
    }

    pub fn forget_the_files_of(&self, gone: &GoneRow) -> Result<(), SessionError> {
        if self.can_come_back(gone) {
            return Ok(());
        }
        self.forget_certificates(&gone.collection, &BTreeSet::from([gone.row.clone()]))
    }

    fn can_come_back(&self, gone: &GoneRow) -> bool {
        let state = self.state();
        let saved = state.ready(&gone.collection);
        let saved = saved.map(|ready| row_ids(&ready.loaded.document));
        let on_screen = state.sheet(&gone.collection);
        let on_screen = on_screen.map(|sheet| row_ids(sheet.document));
        let mut kept = [saved, on_screen].into_iter().flatten();
        kept.any(|rows| rows.contains(&gone.row))
    }

    fn forget_certificates(
        &self,
        collection: &DocPath,
        rows: &BTreeSet<CertificateId>,
    ) -> Result<(), SessionError> {
        let forget = |paths: &mut CertificatePaths| paths.retain(|row, _| !rows.contains(row));
        self.documents.change_certificates(collection, &forget)?;
        Ok(())
    }

    pub(super) fn forget_certificates_gone_since(
        &self,
        before: &Document,
        collection: &DocPath,
    ) -> Result<(), SessionError> {
        let gone = {
            let state = self.state();
            let mut gone = row_ids(before);
            let saved = state
                .ready(collection)
                .map(|ready| row_ids(&ready.loaded.document));
            let on_screen = state.sheet(collection).map(|sheet| row_ids(sheet.document));
            for kept in [saved, on_screen].into_iter().flatten() {
                gone.retain(|row| !kept.contains(row));
            }
            gone
        };
        if gone.is_empty() || self.is_on_another_branch(collection) {
            return Ok(());
        }
        self.forget_certificates(collection, &gone)
    }

    fn change_certificate_rows(
        &self,
        collection: &DocPath,
        change: impl FnOnce(&mut Vec<CertificateRow>),
    ) -> Result<(), SessionError> {
        if collection.kind() != DocKind::Collection {
            return Err(SessionError::NotOpen(collection.clone()));
        }
        self.edit_group(collection, |group| change(&mut group.client_certificates))
    }

    pub fn choose_certificate_file(
        &self,
        collection: &DocPath,
        row: &CertificateId,
        part: CertificatePart,
        file: &Path,
    ) -> Result<(), SessionError> {
        let written = self.choose_file(FileUse::Certificate, file)?;
        let change = |paths: &mut CertificatePaths| {
            let before = paths.remove(row);
            paths.insert(row.clone(), with_a_part(before, part, written.clone()));
        };
        self.documents.change_certificates(collection, &change)?;
        Ok(())
    }

    fn files_of_a_row(
        &self,
        files: &CertificateFiles,
    ) -> Result<(Certificate, String), SendProblem> {
        let real = |file: &str| self.chosen_file(FileUse::Certificate, file);
        let passphrase = SecretValue::new("");
        Ok(match files {
            CertificateFiles::Pem { certificate, key } => {
                let files = Certificate::Pem {
                    certificate: real(certificate)?,
                    key: real(key)?,
                    passphrase,
                };
                (files, certificate.clone())
            }
            CertificateFiles::Pfx(file) => {
                let files = Certificate::Pfx {
                    file: real(file)?,
                    passphrase,
                };
                (files, file.clone())
            }
        })
    }
}

fn main_file(certificate: &Certificate) -> String {
    let (Certificate::Pem {
        certificate: file, ..
    }
    | Certificate::Pfx { file, .. }) = certificate;
    file.to_string_lossy().into_owned()
}

impl FilesHere for WorkspaceSession {
    fn chosen(&self, purpose: FileUse, file: &str) -> Result<PathBuf, SendProblem> {
        self.chosen_file(purpose, file)
    }

    fn of_a_row(
        &self,
        collection: &DocPath,
        row: &CertificateRow,
    ) -> Result<RowCertificate, SendProblem> {
        let missing = || SendProblem::NoCertificateFiles {
            collection: collection.clone(),
            host: row.host.trim().to_owned(),
        };
        let paths = self.documents.load_certificates(collection);
        let paths = paths.map_err(SessionError::from)?;
        let files = files_of(&paths, row).ok_or_else(missing)?;
        let (certificate, written) =
            self.files_of_a_row(files)
                .map_err(|problem| match problem {
                    SendProblem::FileNotChosen(..)
                    | SendProblem::ExternalFile(ExternalFileError::NotFound(_)) => missing(),
                    problem => problem,
                })?;
        let carried = Carried::Certificate {
            document: collection.clone(),
            row: Some(CertificateOfARow {
                id: row.id.clone(),
                host: row.host.trim().to_ascii_lowercase(),
            }),
            file: main_file(&certificate),
            written,
            is_elsewhere: false,
        };
        Ok(RowCertificate {
            certificate,
            carried: carried.seen_from(&self.folder),
        })
    }
}

pub(super) struct OnlyRows<'a>(pub &'a WorkspaceSession);

impl FilesHere for OnlyRows<'_> {
    fn chosen(&self, purpose: FileUse, file: &str) -> Result<PathBuf, SendProblem> {
        Err(SendProblem::FileNotChosen(purpose, PathBuf::from(file)))
    }

    fn of_a_row(
        &self,
        collection: &DocPath,
        row: &CertificateRow,
    ) -> Result<RowCertificate, SendProblem> {
        self.0.of_a_row(collection, row)
    }
}
