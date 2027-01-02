---
name: versions
description: Open before you open, name or merge a pull request, or change the version of the app
type: decision
---

**Rule:** The title of a pull request that changes the app starts with the version it brings: `[v0.1.1] Keep the days and branches of recent folders`. The version is `v` and `Major.Minor.Patch` in square brackets, and the same pull request raises it.

**Means:**

- The title is a plain sentence after the version, without `fix(ui):`. The merge commit gets the same text as its subject, and the number of the pull request as its body.
- The commits inside the branch keep `<type>(<scope>): <subject>`, and no version.
- A pull request that does not change the app has no version in its title and raises none: plans, project memory, docs of the site, CI and scripts.
- Which number goes up: `Patch` for a fix (`0.1.0` to `0.1.1`), `Minor` for a phase or a new feature (`0.1.1` to `0.2.0`), `Major` when something people rely on breaks after `1.0.0`. `docs/guide/versions.md` tells the same to users.
- Two open pull requests cannot bring the same version. The one that merges second takes the next number when it is rebased.

**Why:** The owner decided this on 2026-12-31, after a fix was opened without a new version. The list of pull requests and the history of `main` then show what each version brought.

**How to apply:**

1. Raise `version` in `Cargo.toml` and run `cargo check` so that `Cargo.lock` follows.
2. Give the version its own dated section in `CHANGELOG.md` and its link at the end of the file. `./tasks/release-check.sh <version>` must pass. Correct the date when the release is on another day.
3. Open the pull request with the version in the title.
4. Rebase the branch before every approval, as [[git-flow]] says, and check that the version is still the next one.
5. Merge with the title as the subject and the number as the body: `gh pr merge <number> --merge --subject "[v0.1.1] …" --body "Pull request #<number>" --match-head-commit <sha>`. Never leave out `--body`: GitHub then writes the title a second time, as it did in the 13 merges up to #18, which the owner noticed on 2027-01-02. This goes for pull requests without a version too.
