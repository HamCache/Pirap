use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::request::{Request, RequestSettings};
use pirap_domain::{
    Actor, Address, Delivery, Document, LockedPackage, MOST_PACKAGE_BYTES, PackageChecksum,
    PackageId, PackageLock, PackageName, PackageOffers, PlannedPackage, Registry, plan_packages,
};

use super::group_settings::OnlyRows;
use super::scripts::Scripting;
use super::tokens::for_a_login;
use super::{SessionError, WorkspaceSession};
use crate::ports::{
    AppStoreError, Download, LoadedPackage, LoadedPackages, PackageCall, PackageFiles,
    PackageProgress, PackageQuestion, PackageRefusal, PackageStore, PackageToDownload, ScriptEvent,
    ScriptPlace, SecretHider, SendOrder, SendSettings, StopSwitch, StoreError, UnpackError,
    WhyNoPackage,
};
use crate::sending::{SendProblem, deliveries_to, prepare};

const MOST_BYTES_OF_A_DESCRIPTION: u64 = 64 * 1024 * 1024;
const MOST_BYTES_OF_ALL_DESCRIPTIONS: u64 = 256 * 1024 * 1024;
const FOUND: u16 = 200;
const NOT_FOUND: u16 = 404;

impl From<StoreError> for PackageRefusal {
    fn from(error: StoreError) -> Self {
        Self::Failed(error.to_string())
    }
}

impl From<AppStoreError> for PackageRefusal {
    fn from(error: AppStoreError) -> Self {
        Self::Failed(error.to_string())
    }
}

fn check_stop(stop: &StopSwitch) -> Result<(), PackageRefusal> {
    if stop.is_stopped() {
        Err(PackageRefusal::Stopped)
    } else {
        Ok(())
    }
}

fn sum(sizes: impl Iterator<Item = u64>) -> u64 {
    sizes.fold(0, u64::saturating_add)
}

fn may_be_asked_for(package: &PackageName) -> &'static [Registry] {
    match package.registry() {
        Registry::Npm => &[Registry::Npm],
        Registry::Jsr => &[Registry::Jsr, Registry::Npm],
    }
}

fn refusal_of(wanted: &PackageId, problem: &SendProblem) -> PackageRefusal {
    match problem {
        SendProblem::NotAgreed(_) => PackageRefusal::Declined(wanted.clone()),
        problem => PackageRefusal::Failed(problem.to_string()),
    }
}

struct Unpacking<'a> {
    store: &'a dyn PackageStore,
    stop: &'a StopSwitch,
    room: u64,
}

impl Unpacking<'_> {
    fn unpack(
        &mut self,
        package: &PackageId,
        archive: &[u8],
    ) -> Result<PackageFiles, PackageRefusal> {
        let files = self.store.unpack(archive, self.room, self.stop);
        let files = files.map_err(|why| match why {
            UnpackError::Stopped => PackageRefusal::Stopped,
            UnpackError::LargerThan(_) => PackageRefusal::TooLarge {
                package: package.clone(),
                size: None,
                present: MOST_PACKAGE_BYTES - self.room,
                most: MOST_PACKAGE_BYTES,
            },
            why @ (UnpackError::OutsideItsFolder(_)
            | UnpackError::NotAFile(_)
            | UnpackError::NeedsANativePart(_)
            | UnpackError::Unreadable) => PackageRefusal::Unusable {
                package: package.clone(),
                why,
            },
        })?;
        self.room = self.room.saturating_sub(files.size());
        check_stop(self.stop)?;
        Ok(files)
    }
}

struct Allowance {
    for_each: u64,
    for_all: u64,
    left: Cell<u64>,
}

impl Allowance {
    fn new(for_each: u64, for_all: u64) -> Self {
        Self {
            for_each,
            for_all,
            left: Cell::new(for_all),
        }
    }

    fn for_the_next(&self) -> u64 {
        self.for_each.min(self.left.get())
    }

    fn limit_of_the_next(&self) -> u64 {
        if self.left.get() < self.for_each {
            self.for_all
        } else {
            self.for_each
        }
    }

    fn take(&self, bytes: u64) {
        self.left.set(self.left.get().saturating_sub(bytes));
    }
}

struct Plan {
    packages: Vec<PlannedPackage>,
    archives_here: BTreeMap<PackageId, Vec<u8>>,
    new: Vec<PackageToDownload>,
    size: u64,
    used: u64,
    used_by_others: u64,
}

struct Getting<'a> {
    scripting: &'a Scripting<'a>,
    place: &'a ScriptPlace,
    line: Option<u32>,
    wanted: PackageId,
    to_a_registry: SendOrder,
    descriptions: Allowance,
    archives: Allowance,
    stop: &'a StopSwitch,
}

impl WorkspaceSession {
    pub fn is_in_the_package_lock(&self, package: &PackageId, checksum: &PackageChecksum) -> bool {
        let lock = self.documents.load_package_lock().ok();
        let locked = lock.as_ref().and_then(|lock| lock.get(package));
        locked.is_some_and(|locked| locked.checksum == *checksum)
    }
}

impl Getting<'_> {
    fn store(&self) -> &dyn PackageStore {
        &*self.scripting.ports.packages.store
    }

    fn address(&self, registry: Registry) -> &str {
        self.scripting.ports.packages.registries.address(registry)
    }

    fn get(
        &self,
        name: &PackageName,
        url: String,
        allowance: &Allowance,
        tell: impl Fn(u64) + Send + Sync + 'static,
    ) -> Result<Vec<u8>, PackageRefusal> {
        self.ask_about_a_registry_that_is_new(name.registry())?;
        let order = SendOrder {
            url,
            ..self.to_a_registry.clone()
        };
        let download = Download::new(allowance.for_the_next(), tell);
        let answer = (self.scripting.ports.sender).download(&order, &download, self.stop);
        check_stop(self.stop)?;
        let not_here = |why| PackageRefusal::NoAnswer {
            package: name.clone(),
            why,
        };
        if download.is_too_large() {
            return Err(not_here(WhyNoPackage::LongerThan(
                allowance.limit_of_the_next(),
            )));
        }
        allowance.take(answer.as_ref().map_or(0, |answer| answer.body_size));
        match answer {
            Ok(answer) if answer.status == FOUND => Ok(answer.body),
            Ok(answer) => Err(not_here(WhyNoPackage::Status(answer.status))),
            Err(error) => Err(not_here(error.into())),
        }
    }

    fn ask_about_a_registry_that_is_new(&self, registry: Registry) -> Result<(), PackageRefusal> {
        if may_be_asked_for(&self.wanted.name).contains(&registry) {
            return Ok(());
        }
        let settings = &self.to_a_registry.settings;
        let deliveries = self.scripting.deliveries_to_a_registry(registry, settings);
        let agreed = deliveries.and_then(|deliveries| {
            let gate = self.scripting.gate;
            gate.pass_while_others_wait(&deliveries, self.stop)
        });
        check_stop(self.stop)?;
        agreed.map_err(|problem| refusal_of(&self.wanted, &problem))
    }

    fn offers_of(&self, name: &PackageName) -> Result<PackageOffers, PackageRefusal> {
        let url = format!("{}/{}", self.address(name.registry()), name.for_npm());
        let answer = self.get(name, url, &self.descriptions, |_| {});
        let answer = answer.map_err(|refusal| match refusal {
            PackageRefusal::NoAnswer {
                package,
                why: WhyNoPackage::Status(NOT_FOUND),
            } => PackageRefusal::NotFound(package),
            refusal => refusal,
        })?;
        Ok(PackageOffers::read(name, &answer)?)
    }

    fn is_in_its_registry(&self, package: &PlannedPackage) -> bool {
        let address = self.address(package.id.name.registry());
        let rest = package.archive.strip_prefix(address);
        rest.is_some_and(|rest| rest.starts_with('/'))
    }

    fn plan(&self, lock: &PackageLock) -> Result<Plan, PackageRefusal> {
        let packages = plan_packages(&self.wanted, lock, |name| self.offers_of(name))?;
        let (mut archives_here, mut new) = (BTreeMap::new(), Vec::new());
        for package in &packages {
            if !self.is_in_its_registry(package) {
                return Err(PackageRefusal::OutsideItsRegistry(package.id.clone()));
            }
            let archive = self.store().find(&package.checksum)?;
            if archive.is_none() || lock.get(&package.id).is_none() {
                new.push(PackageToDownload {
                    id: package.id.clone(),
                    size: package.size,
                });
            }
            archives_here.extend(archive.map(|archive| (package.id.clone(), archive)));
        }
        let all_but = |is_left_out: &dyn Fn(&PackageId) -> bool| {
            let kept = lock.iter().filter(|(id, _)| !is_left_out(id));
            sum(kept.map(|(_, locked)| locked.size))
        };
        Ok(Plan {
            size: sum(new.iter().filter_map(|one| one.size)),
            used: all_but(&|id| new.iter().any(|one| one.id == *id)),
            used_by_others: all_but(&|id| packages.iter().any(|one| one.id == *id)),
            packages,
            archives_here,
            new,
        })
    }

    fn ask(&self, plan: &Plan) -> Result<(), PackageRefusal> {
        if plan.used.saturating_add(plan.size) > MOST_PACKAGE_BYTES {
            return Err(PackageRefusal::TooLarge {
                package: self.wanted.clone(),
                size: Some(plan.size),
                present: plan.used,
                most: MOST_PACKAGE_BYTES,
            });
        }
        let addresses = plan.new.iter().map(|one| one.id.name.registry());
        let hosts = addresses.filter_map(|registry| {
            let address = Address::of(self.address(registry)).ok()?;
            Some(address.host)
        });
        let question = PackageQuestion {
            script: self.place.clone(),
            line: self.line,
            wanted: self.wanted.clone(),
            packages: plan.new.clone(),
            hosts: hosts.collect(),
            size: plan.size,
            used: plan.used,
            most: MOST_PACKAGE_BYTES,
        };
        check_stop(self.stop)?;
        let consent = self.scripting.gate.consent;
        let is_allowed = consent.may_download_packages(&question, self.stop);
        check_stop(self.stop)?;
        if is_allowed {
            Ok(())
        } else {
            Err(PackageRefusal::Declined(self.wanted.clone()))
        }
    }

    fn download(
        &self,
        package: &PlannedPackage,
        number: usize,
        of: usize,
    ) -> Result<Vec<u8>, PackageRefusal> {
        let progress = PackageProgress {
            script: self.place.clone(),
            line: self.line,
            package: package.id.clone(),
            number,
            of,
            bytes: 0,
            size: package.size,
        };
        let watcher = self.scripting.ports.watcher.clone();
        let request = self.scripting.path.clone();
        let tell = move |bytes| {
            let progress = PackageProgress {
                bytes,
                ..progress.clone()
            };
            watcher.saw(&request, &ScriptEvent::Downloading(progress));
        };
        tell(0);
        let name = &package.id.name;
        let archive = self.get(name, package.archive.clone(), &self.archives, tell)?;
        let received = PackageChecksum::of(&archive);
        if received == package.checksum {
            Ok(archive)
        } else {
            Err(PackageRefusal::ChecksumDiffers {
                package: package.id.clone(),
                saved: package.checksum.clone(),
                received,
            })
        }
    }

    fn fetch(&self, mut plan: Plan) -> Result<LoadedPackages, PackageRefusal> {
        let of = plan.packages.len() - plan.archives_here.len();
        let mut unpacking = Unpacking {
            store: self.store(),
            stop: self.stop,
            room: MOST_PACKAGE_BYTES.saturating_sub(plan.used_by_others),
        };
        let (mut loaded, mut downloaded) = (BTreeMap::new(), Vec::new());
        for package in plan.packages {
            let archive = match plan.archives_here.remove(&package.id) {
                Some(archive) => archive,
                None => {
                    let archive = self.download(&package, downloaded.len() + 1, of)?;
                    downloaded.push(archive.clone());
                    archive
                }
            };
            let package_loaded = LoadedPackage {
                files: unpacking.unpack(&package.id, &archive)?,
                dependencies: package.dependencies,
            };
            loaded.insert(package.id, (package_loaded, package.checksum));
        }
        let locked = loaded.iter().map(|(id, (one, checksum))| {
            let locked = LockedPackage {
                checksum: checksum.clone(),
                size: one.files.size(),
                dependencies: one.dependencies.clone(),
            };
            (id.clone(), locked)
        });
        self.keep(&locked.collect(), &downloaded)?;
        let packages = loaded.into_iter().map(|(id, (one, _))| (id, one));
        Ok(LoadedPackages {
            wanted: self.wanted.clone(),
            packages: packages.collect(),
        })
    }

    fn keep(&self, new: &PackageLock, archives: &[Vec<u8>]) -> Result<(), PackageRefusal> {
        let session = self.scripting.session;
        session.work_on_private_files(|_| {
            self.check_the_branch()?;
            self.check_what_others_added(new, &session.documents.load_package_lock()?)?;
            check_stop(self.stop)?;
            for archive in archives {
                self.store().keep(archive)?;
            }
            session.documents.change_package_lock(&|lock| {
                for (package, locked) in new.iter() {
                    lock.add(package.clone(), locked.clone());
                }
            })?;
            Ok(())
        })
    }

    fn check_the_branch(&self) -> Result<(), PackageRefusal> {
        let state = self.scripting.session.state();
        let sent_on = &self.scripting.on_screen.head.branch;
        if state.head.branch == state.followed.now(sent_on) {
            Ok(())
        } else {
            Err(PackageRefusal::Failed(
                SessionError::BranchMoved.to_string(),
            ))
        }
    }

    fn check_what_others_added(
        &self,
        new: &PackageLock,
        lock: &PackageLock,
    ) -> Result<(), PackageRefusal> {
        for (package, locked) in new.iter() {
            if let Some(saved) = lock.get(package)
                && saved.checksum != locked.checksum
            {
                return Err(PackageRefusal::ChecksumDiffers {
                    package: package.clone(),
                    saved: saved.checksum.clone(),
                    received: locked.checksum.clone(),
                });
            }
        }
        let others = lock.iter().filter(|(id, _)| new.get(id).is_none());
        let present = sum(others.map(|(_, locked)| locked.size));
        if present.saturating_add(new.size()) > MOST_PACKAGE_BYTES {
            return Err(PackageRefusal::TooLarge {
                package: self.wanted.clone(),
                size: Some(new.size()),
                present,
                most: MOST_PACKAGE_BYTES,
            });
        }
        Ok(())
    }
}

impl Scripting<'_> {
    pub(super) fn package(
        &self,
        place: &ScriptPlace,
        call: &PackageCall,
        stop: &StopSwitch,
    ) -> Result<LoadedPackages, PackageRefusal> {
        if self.hides_a_part_of(&call.typed) {
            return Err(PackageRefusal::HoldsASecret);
        }
        let wanted: PackageId = call.typed.parse()?;
        check_stop(stop)?;
        let documents = &self.session.documents;
        if let Some(ready) = self.packages_here(&wanted, &documents.load_package_lock()?, stop)? {
            return Ok(ready);
        }
        if *self.gate.actor != Actor::User {
            return Err(PackageRefusal::OnlyTheUser(wanted));
        }
        let to_a_registry = self.order_to_a_registry(&wanted, stop)?;
        let _others_wait = self.gate.wait_for_my_question();
        check_stop(stop)?;
        let lock = documents.load_package_lock()?;
        if let Some(ready) = self.packages_here(&wanted, &lock, stop)? {
            return Ok(ready);
        }
        let getting = Getting {
            scripting: self,
            place,
            line: call.line,
            wanted,
            to_a_registry,
            descriptions: Allowance::new(
                MOST_BYTES_OF_A_DESCRIPTION,
                MOST_BYTES_OF_ALL_DESCRIPTIONS,
            ),
            archives: Allowance::new(MOST_PACKAGE_BYTES, MOST_PACKAGE_BYTES),
            stop,
        };
        let plan = getting.plan(&lock)?;
        getting.ask(&plan)?;
        let fetched = getting.fetch(plan);
        self.ports.watcher.has_downloaded(self.path);
        fetched
    }

    fn packages_here(
        &self,
        wanted: &PackageId,
        lock: &PackageLock,
        stop: &StopSwitch,
    ) -> Result<Option<LoadedPackages>, PackageRefusal> {
        let Some(needed) = lock.with_all_it_needs(wanted) else {
            return Ok(None);
        };
        let store = &*self.ports.packages.store;
        let mut archives = Vec::new();
        for (package, locked) in needed.iter() {
            let Some(archive) = store.find(&locked.checksum)? else {
                return Ok(None);
            };
            archives.push((package, locked, archive));
        }
        let mut unpacking = Unpacking {
            store,
            stop,
            room: MOST_PACKAGE_BYTES,
        };
        let mut packages = BTreeMap::new();
        for (package, locked, archive) in archives {
            let loaded = LoadedPackage {
                files: unpacking.unpack(package, &archive)?,
                dependencies: locked.dependencies.clone(),
            };
            packages.insert(package.clone(), loaded);
        }
        Ok(Some(LoadedPackages {
            wanted: wanted.clone(),
            packages,
        }))
    }

    fn deliveries_to_a_registry(
        &self,
        registry: Registry,
        settings: &SendSettings,
    ) -> Result<BTreeSet<Delivery>, SendProblem> {
        let to = Address::of(self.ports.packages.registries.address(registry))?;
        let carried = self.reached().carried_to(&to, settings);
        let carried = carried.into_iter().collect();
        let environment = self.on_screen.environment.as_ref().map(|level| &level.path);
        Ok(deliveries_to(&to, settings, carried, environment))
    }

    fn order_to_a_registry(
        &self,
        wanted: &PackageId,
        stop: &StopSwitch,
    ) -> Result<SendOrder, PackageRefusal> {
        let registries = &self.ports.packages.registries;
        let mut settings = RequestSettings::default();
        if let Document::Request(own) = &self.on_screen.document {
            settings.proxy = own.settings.proxy.clone();
            settings.timeout_ms = own.settings.timeout_ms;
        }
        let request = Request {
            url: registries.address(wanted.name.registry()).to_owned(),
            settings,
            ..Request::default()
        };
        let mut on_screen = self.on_screen.clone();
        on_screen.document = Document::Request(Box::new(request));
        on_screen.own.auth = None;
        for level in &mut on_screen.groups {
            level.auth = None;
            level.group.headers.clear();
            level.group.client_certificates.clear();
        }
        let refusal_of = |problem| refusal_of(wanted, &problem);
        let finder = self.session.state().finder.clone();
        let around = self.around(stop);
        let prepared = prepare(&on_screen, &finder, &OnlyRows(self.session), around);
        let prepared = prepared.map_err(refusal_of)?;
        let settings = for_a_login(&prepared.order.settings);
        let mut deliveries = prepared.to_the_proxy;
        for registry in may_be_asked_for(&wanted.name) {
            let to_it = self.deliveries_to_a_registry(*registry, &settings);
            deliveries.append(&mut to_it.map_err(refusal_of)?);
        }
        let agreed = self.gate.pass(&deliveries, stop);
        check_stop(stop)?;
        agreed.map_err(refusal_of)?;
        Ok(SendOrder {
            settings,
            ..prepared.order
        })
    }

    fn hides_a_part_of(&self, text: &str) -> bool {
        self.hider.hide(text.to_owned()) != text || self.hidden(text).as_str() != text
    }

    pub(super) fn hidden_refusal(&self, refusal: PackageRefusal) -> PackageRefusal {
        let shown = refusal.to_string();
        let hidden = self.hidden(&shown);
        if hidden.as_str() == shown {
            refusal
        } else {
            PackageRefusal::Failed(hidden.to_string())
        }
    }
}
