use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

use gpui_kit::{Context, Window};
use pirap_application::session::{UnreadyFile, WorkspaceSession, attached_to};
use pirap_domain::{PackageChecksum, PackageId};

use super::promised_checksum;
use crate::desk::Desk;
use crate::screens::request::model::RequestModel;
use crate::screens::request::outcome::Reply;

type Promise = (PackageId, PackageChecksum);

#[derive(Default)]
pub(super) struct Wanted {
    files: BTreeSet<String>,
    promise: Option<Promise>,
}

impl Wanted {
    pub fn by(model: &RequestModel) -> Self {
        let Some(page) = &model.page else {
            return Self::default();
        };
        let files = attached_to(&page.request.body).map(str::to_owned);
        Self {
            files: files.collect(),
            promise: promised_checksum(&page.reply),
        }
    }

    fn is_nothing(&self) -> bool {
        self.files.is_empty() && self.promise.is_none()
    }

    fn look(self, session: &WorkspaceSession) -> Found {
        let files = self.files.into_iter().map(|file| {
            let why = session.why_unready(&file);
            (file, why)
        });
        let promises = self.promise.into_iter().map(|(package, checksum)| {
            let is_locked = session.is_in_the_package_lock(&package, &checksum);
            ((package, checksum), is_locked)
        });
        Found {
            files: files.collect(),
            promises: promises.collect(),
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
struct Found {
    files: BTreeMap<String, Option<UnreadyFile>>,
    promises: BTreeMap<Promise, bool>,
}

#[derive(Default)]
pub(super) struct OnDisk {
    known: Found,
    is_looking: bool,
    next: Option<Wanted>,
}

impl OnDisk {
    pub fn unready<'a>(
        &self,
        files: impl Iterator<Item = &'a str>,
    ) -> BTreeMap<String, UnreadyFile> {
        let unready = files.filter_map(|file| {
            let why = self.known.files.get(file).copied().flatten()?;
            Some((file.to_owned(), why))
        });
        unready.collect()
    }

    pub fn is_in_the_lock(&self, reply: &Reply) -> bool {
        promised_checksum(reply)
            .is_some_and(|promise| self.known.promises.get(&promise).copied().unwrap_or(true))
    }

    fn learn(&mut self, found: Found) -> bool {
        let before = self.known.clone();
        self.known.files.extend(found.files);
        self.known.promises.extend(found.promises);
        self.known != before
    }
}

impl Desk {
    pub(super) fn look_at_the_disk(
        &mut self,
        wanted: Wanted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        let disk = &mut open.request.disk;
        if disk.is_looking {
            disk.next = Some(wanted);
            return;
        }
        if wanted.is_nothing() {
            return;
        }
        disk.is_looking = true;
        self.in_background(
            window,
            cx,
            move |session| {
                let look = AssertUnwindSafe(|| wanted.look(session));
                catch_unwind(look).unwrap_or_default()
            },
            |desk, found, window, cx| {
                let Some(open) = &mut desk.open else {
                    return;
                };
                let disk = &mut open.request.disk;
                disk.is_looking = false;
                let next = disk.next.take();
                if disk.learn(found) {
                    desk.show_requests(window, cx);
                } else if let Some(next) = next {
                    desk.look_at_the_disk(next, window, cx);
                }
            },
        );
    }
}
