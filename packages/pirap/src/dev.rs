use std::ffi::OsString;
use std::path::PathBuf;

use pirap_domain::{LanguageCode, Theme};
use pirap_ui::dev::Picture;
use pirap_ui::dev::states::STATES;

pub const OPTION: &str = "--state";

pub fn read(
    is_background: bool,
    arguments: impl Iterator<Item = OsString>,
) -> Result<Picture, String> {
    let mut arguments = arguments.map(|argument| argument.to_string_lossy().into_owned());
    let state = arguments.next().unwrap_or_default();
    if !STATES.contains(&state.as_str()) {
        return Err(format!("the states are {}", STATES.join(", ")));
    }
    let mut picture = Picture {
        state,
        theme: Theme::Light,
        language: LanguageCode::default(),
        is_background,
    };
    while let Some(option) = arguments.next() {
        let value = arguments.next().unwrap_or_default();
        match (option.as_str(), value.as_str()) {
            ("--theme", "light") => picture.theme = Theme::Light,
            ("--theme", "dark") => picture.theme = Theme::Dark,
            ("--language", code) => {
                picture.language = LanguageCode::parse(code).map_err(|error| error.to_string())?;
            }
            _ => return Err("the options are --theme light|dark and --language en|th".to_owned()),
        }
    }
    Ok(picture)
}

pub fn folder() -> PathBuf {
    std::env::temp_dir().join(format!("pirap-dev-{}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(arguments: &[&str]) -> Result<Picture, String> {
        read(true, arguments.iter().map(OsString::from))
    }

    #[test]
    fn a_state_can_be_asked_for_in_each_theme_and_language() {
        let asked = picture(&["env-list", "--theme", "dark", "--language", "th"]);
        let asked = asked.expect("the state is known");
        assert_eq!(
            (asked.state.as_str(), asked.theme),
            ("env-list", Theme::Dark)
        );
        assert_eq!(asked.language.as_str(), "th");
        assert!(asked.is_background);
    }

    #[test]
    fn an_unknown_state_lists_the_known_ones() {
        let refused = picture(&["env-lost"]).expect_err("there is no such state");
        assert!(refused.contains("env-list") && refused.contains("set-ask"));
        assert!(picture(&["env-list", "--theme", "blue"]).is_err());
    }

    #[test]
    fn a_state_never_uses_the_folder_of_the_app() {
        assert_ne!(Some(folder()), pirap_store::AppFolder::default_path());
        assert!(folder().starts_with(std::env::temp_dir()));
    }
}
