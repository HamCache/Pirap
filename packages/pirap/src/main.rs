#[cfg(feature = "dev")]
mod dev;
mod launch;
mod pages;
#[cfg(feature = "perf")]
mod perf;
mod sending;
mod system;

use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;

use pirap_application::{App, AppPorts};
use pirap_codec::EnvironmentCodec;
use pirap_store::{AppFolder, FileOptions, FolderWorkspaces, SystemUsage, UserFiles};
use pirap_ui::desk::Backend;

use launch::{Call, USAGE};
use pages::WebPages;
use system::{MacClipboard, RandomIds, SystemClock, VsCode, licences_beside, wants_less_motion};

const SETTINGS_FILE: &str = "settings.yaml";
const PAGE_RULES: &str = "page-rules";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn backend(folder: PathBuf) -> Backend {
    let store = Arc::new(AppFolder::at(&folder));
    let sending =
        sending::send_ports(store.clone()).expect("macOS starts the threads that send requests");
    let clock = Arc::new(SystemClock);
    let app = App::start(AppPorts {
        workspaces: Arc::new(FolderWorkspaces::new(FileOptions::default())),
        store,
        clock: clock.clone(),
        ids: Arc::new(RandomIds::default()),
        editor: Arc::new(VsCode::default()),
        codec: Arc::new(EnvironmentCodec),
        files: Arc::new(UserFiles::default()),
    });
    Backend {
        app: Arc::new(app),
        clock,
        clipboard: Arc::new(MacClipboard),
        browser: sending.browser.clone(),
        usage: Arc::new(SystemUsage::default()),
        sending,
        pages: Rc::new(WebPages {
            rules_folder: folder.join(PAGE_RULES),
        }),
        settings_file: folder.join(SETTINGS_FILE),
        licences: std::env::current_exe()
            .ok()
            .and_then(|program| licences_beside(&program)),
        version: VERSION.into(),
    }
}

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1);
    match launch::read(arguments, std::env::var_os("PIRAP_BACKGROUND")) {
        Ok(Call::Version) => {
            println!("pirap {VERSION}");
            ExitCode::SUCCESS
        }
        Ok(Call::Open(launch)) => {
            let Some(folder) = AppFolder::default_path() else {
                eprintln!(
                    "pirap: there is no home folder, so set {}",
                    AppFolder::VARIABLE
                );
                return ExitCode::FAILURE;
            };
            let launch = pirap_ui::window::Launch {
                wants_less_motion: wants_less_motion(),
                ..launch
            };
            pirap_ui::window::run(backend(folder), launch);
            ExitCode::SUCCESS
        }
        #[cfg(feature = "dev")]
        Ok(Call::State(picture)) => {
            pirap_ui::dev::run(backend(dev::folder()), picture);
            ExitCode::SUCCESS
        }
        #[cfg(feature = "perf")]
        Ok(Call::Perf(call)) => perf::run(call),
        Err(error) => {
            eprintln!("pirap: {error}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
