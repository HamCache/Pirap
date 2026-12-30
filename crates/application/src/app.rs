use std::sync::Arc;

use pirap_domain::history::SettingName;
use pirap_domain::{Actor, Event, HistoryLimits, WorkspaceRoot};

use crate::ports::{
    AppStore, AppStoreError, Clock, EditorError, EditorOpener, EnvironmentFiles, ExternalFiles,
    IdSource, Inspection, PruneReport, PruneRule, StoreError, Workspaces,
};
use crate::session::{Notice, NoticeSink, SessionError, WorkspaceSession};
use crate::settings::{SettingChange, SettingsBook};

#[derive(Clone)]
pub struct AppPorts {
    pub workspaces: Arc<dyn Workspaces>,
    pub store: Arc<dyn AppStore>,
    pub clock: Arc<dyn Clock>,
    pub ids: Arc<dyn IdSource>,
    pub editor: Arc<dyn EditorOpener>,
    pub codec: Arc<dyn EnvironmentFiles>,
    pub files: Arc<dyn ExternalFiles>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum LimitChange {
    Applied(PruneReport),
    WouldRemove(PruneReport),
}

pub struct App {
    ports: AppPorts,
    settings: Arc<SettingsBook>,
}

impl App {
    pub fn start(ports: AppPorts) -> Self {
        let settings = Arc::new(SettingsBook::read(ports.store.clone()));
        Self { ports, settings }
    }

    pub fn settings(&self) -> &Arc<SettingsBook> {
        &self.settings
    }

    pub fn inspect(&self, root: &WorkspaceRoot) -> Result<Inspection, StoreError> {
        self.ports.workspaces.inspect(root)
    }

    pub fn open(
        &self,
        root: &WorkspaceRoot,
        notify: NoticeSink,
    ) -> Result<Arc<WorkspaceSession>, SessionError> {
        let session =
            WorkspaceSession::open(&self.ports, self.settings.clone(), root, notify.clone())?;
        if self.settings.trouble().is_none() {
            self.settings.change(SettingChange::WorkspaceOpened {
                root: root.clone(),
                at: self.ports.clock.now(),
            });
            if let Err(error) = self.settings.write() {
                notify(Notice::Trouble(error.into()));
            }
        }
        Ok(session)
    }

    pub fn forget_workspace(&self, root: &WorkspaceRoot) -> Result<(), AppStoreError> {
        self.settings
            .change(SettingChange::WorkspaceForgotten(root.clone()));
        self.settings.write()
    }

    pub fn open_in_editor(&self, root: &WorkspaceRoot) -> Result<(), EditorError> {
        self.ports.editor.open_folder(root)
    }

    pub fn change_history_limits(
        &self,
        limits: HistoryLimits,
        session: Option<&WorkspaceSession>,
        is_confirmed: bool,
    ) -> Result<LimitChange, SessionError> {
        let before = self.settings.current().history;
        if let Some(session) = session {
            let report = session.preview_removal(PruneRule::KeepWithin(limits))?;
            if report.removed > 0 && !is_confirmed {
                return Ok(LimitChange::WouldRemove(report));
            }
        }
        self.settings.change(SettingChange::HistoryLimits(limits));
        self.settings.write()?;
        let Some(session) = session else {
            return Ok(LimitChange::Applied(PruneReport::default()));
        };
        for (setting, from, to) in [
            (SettingName::HistoryDays, before.days, limits.days),
            (
                SettingName::HistoryMegabytes,
                before.megabytes,
                limits.megabytes,
            ),
        ] {
            if from != to {
                session.record(&Actor::User, |privacy| Event::SettingChanged {
                    setting,
                    from: privacy.hide(None, &from.to_string()),
                    to: privacy.hide(None, &to.to_string()),
                });
            }
        }
        session.apply_limits().map(LimitChange::Applied)
    }
}
