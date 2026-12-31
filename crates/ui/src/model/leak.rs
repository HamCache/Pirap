use pirap_application::ports::NotPrivate;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leak {
    pub file: String,
    pub reason: NotPrivate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exposed {
    pub files: usize,
    pub first: Leak,
}

impl Leak {
    pub fn name(&self) -> &str {
        self.file.rsplit('/').next().unwrap_or(&self.file)
    }

    pub fn command(&self) -> Option<String> {
        match self.reason {
            NotPrivate::TrackedByGit => Some(git_command("rm --cached", &self.file)),
            NotPrivate::NotIgnored => None,
        }
    }

    pub fn rule(&self) -> String {
        let by_ending = ["*.secret", "*.local"];
        let by_folder = ["pirap/history/", "pirap/drafts/", "pirap/.state/"];
        let ending = by_ending
            .into_iter()
            .find(|rule| self.file.ends_with(&rule[1..]));
        let folder = || {
            by_folder
                .into_iter()
                .find(|folder| self.file.starts_with(folder))
        };
        ending
            .or_else(folder)
            .map_or_else(|| self.file.clone(), str::to_owned)
    }
}

pub fn git_command(action: &str, name: &str) -> String {
    let end_of_options = if name.starts_with('-') { "-- " } else { "" };
    format!("git {action} {end_of_options}{}", shell_word(name))
}

fn shell_word(name: &str) -> String {
    let is_plain = name
        .chars()
        .all(|letter| letter.is_alphanumeric() || "/._-+@".contains(letter));
    if is_plain {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leak(file: &str, reason: NotPrivate) -> Leak {
        Leak {
            file: file.to_owned(),
            reason,
        }
    }

    #[test]
    fn a_tracked_file_has_one_command_that_can_be_pasted() {
        let command = |file| leak(file, NotPrivate::TrackedByGit).command();
        assert_eq!(
            command("pirap/environments/dev.secret").as_deref(),
            Some("git rm --cached pirap/environments/dev.secret")
        );
        assert_eq!(
            command("pirap/environments/a; rm b.secret").as_deref(),
            Some("git rm --cached 'pirap/environments/a; rm b.secret'")
        );
        assert_eq!(
            command("-f/dev.secret").as_deref(),
            Some("git rm --cached -- -f/dev.secret")
        );
        assert_eq!(leak("pirap/a", NotPrivate::NotIgnored).command(), None);
    }

    #[test]
    fn a_rule_covers_its_file() {
        let rule = |file| leak(file, NotPrivate::NotIgnored).rule();
        assert_eq!(rule("pirap/environments/dev.secret"), "*.secret");
        assert_eq!(rule("pirap/environments/dev.local"), "*.local");
        assert_eq!(rule("pirap/history/2026-12.jsonl"), "pirap/history/");
        assert_eq!(rule("pirap/other.json"), "pirap/other.json");
    }
}
