mod before_store;
mod launch;
mod system;

use std::process::ExitCode;
use std::sync::Arc;

use pirap_ui::desk::Backend;

use before_store::{NoWorkspaces, SettingsInMemory, data_folder};
use launch::{Call, USAGE};
use system::{SystemClock, VsCode};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1);
    match launch::read(arguments, std::env::var_os("PIRAP_BACKGROUND")) {
        Ok(Call::Version) => {
            println!("pirap {VERSION}");
            ExitCode::SUCCESS
        }
        Ok(Call::Open(launch)) => {
            let backend = Backend {
                app: Arc::new(SettingsInMemory::default()),
                workspaces: Arc::new(NoWorkspaces),
                editor: Arc::new(VsCode::default()),
                clock: Arc::new(SystemClock),
                settings_file: data_folder().join("settings.yaml"),
                licences: None,
                version: VERSION.into(),
            };
            pirap_ui::window::run(backend, launch);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("pirap: {error}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
