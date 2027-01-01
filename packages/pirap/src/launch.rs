use std::ffi::OsString;
use std::path::PathBuf;

use pirap_ui::window::Launch;

pub const USAGE: &str = "usage: pirap [--workspace PATH] [--version]";

#[derive(Debug, PartialEq, Eq)]
pub enum Call {
    DrawSvg,
    Version,
    Open(Launch),
    #[cfg(feature = "dev")]
    State(pirap_ui::dev::Picture),
    #[cfg(feature = "perf")]
    Perf(crate::perf::Call),
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    #[error("--workspace needs a folder")]
    NoFolder,
    #[cfg(feature = "dev")]
    #[error("{0}")]
    NoState(String),
    #[error("unknown argument {}", .0.display())]
    Unknown(OsString),
}

pub fn read(
    arguments: impl IntoIterator<Item = OsString>,
    background: Option<OsString>,
) -> Result<Call, CallError> {
    let mut arguments = arguments.into_iter();
    let mut launch = Launch {
        workspace: None,
        is_background: background.is_some_and(|value| value == "1"),
        ..Launch::default()
    };
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--version" | "-V") => return Ok(Call::Version),
            Some(crate::svg::OPTION) => return Ok(Call::DrawSvg),
            Some("--workspace") => {
                let folder = arguments
                    .next()
                    .filter(|folder| !folder.is_empty())
                    .ok_or(CallError::NoFolder)?;
                let folder = PathBuf::from(folder);
                launch.workspace = Some(std::path::absolute(&folder).unwrap_or(folder));
            }
            #[cfg(feature = "dev")]
            Some(crate::dev::OPTION) => {
                let picture = crate::dev::read(launch.is_background, arguments);
                return picture.map(Call::State).map_err(CallError::NoState);
            }
            #[cfg(feature = "perf")]
            Some(crate::perf::OPTION | crate::perf::ONE_RUN) => {
                let is_one_run = argument == crate::perf::ONE_RUN;
                let call = crate::perf::read(is_one_run, arguments).ok_or(CallError::NoFolder)?;
                return Ok(Call::Perf(call));
            }
            Some(_) | None => return Err(CallError::Unknown(argument)),
        }
    }
    Ok(Call::Open(launch))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(arguments: &[&str], background: Option<&str>) -> Result<Call, CallError> {
        read(
            arguments.iter().map(OsString::from),
            background.map(OsString::from),
        )
    }

    #[test]
    fn a_plain_start_opens_the_window_in_front() {
        assert_eq!(call(&[], None), Ok(Call::Open(Launch::default())));
        assert_eq!(call(&[], Some("0")), Ok(Call::Open(Launch::default())));
    }

    #[test]
    fn a_workspace_and_the_background_are_read() {
        let folder = "/work/-ร้าน ค้า";
        assert_eq!(
            call(&["--workspace", folder], Some("1")),
            Ok(Call::Open(Launch {
                workspace: Some(folder.into()),
                is_background: true,
                ..Launch::default()
            }))
        );
    }

    #[test]
    fn a_relative_folder_becomes_absolute() {
        let Ok(Call::Open(launch)) = call(&["--workspace", "shop"], None) else {
            panic!("the call opens a window");
        };
        let folder = launch.workspace.expect("a folder was given");
        assert!(folder.is_absolute() && folder.ends_with("shop"));
    }

    #[test]
    fn the_call_that_draws_an_svg_is_known_but_not_told() {
        assert_eq!(call(&["--draw-svg"], Some("1")), Ok(Call::DrawSvg));
        assert!(!USAGE.contains("svg"));
    }

    #[test]
    fn a_wrong_call_is_refused() {
        assert_eq!(call(&["--workspace"], None), Err(CallError::NoFolder));
        assert_eq!(call(&["--workspace", ""], None), Err(CallError::NoFolder));
        assert_eq!(
            call(&["shop"], None),
            Err(CallError::Unknown("shop".into()))
        );
    }
}
