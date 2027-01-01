#![forbid(unsafe_code)]

mod app;
pub mod app_usage;
pub mod completion;
mod document_fields;
mod draft_secrets;
mod one_variable;
pub mod ports;
mod privacy;
pub mod save_guard;
mod secret_fields;
mod secret_finder;
mod sending;
pub mod session;
mod settings;
mod tabs;
mod text_edit;
mod turns;
mod variables;

#[cfg(feature = "testing")]
pub mod testing;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use app::{App, AppPorts, LimitChange};
pub use document_fields::FieldPlace;
pub use secret_finder::SecretFinder;
pub use sending::{
    DrawnByScript, FileUse, LoginProblem, Missing, ScriptProblem, ScriptReport, SendPorts,
    SendProblem, SentAnswer, StoppedByScript, WhyMissing, WhyStopped,
};
pub use settings::{SettingChange, SettingsBook};
pub use variables::{EditError, RowValue, VariableEdit, VariableRow};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
