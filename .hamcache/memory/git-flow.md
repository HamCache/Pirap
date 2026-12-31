---
name: git-flow
description: Open before any commit, branch, push, PR, approval, merge or release
type: decision
---

**Rule:** `main` changes only when a pull request is merged into it. All other work happens on a branch named `<type>/<name>`, and that branch is rebased onto the latest `main` before the pull request is approved.

**Means:** Nobody pushes to `main`, a one-line fix or a docs change included. The type says what the work is, with the same words as the commit messages: `feat` for new behavior and the build phases (such as `feat/phase-1-workspace`), `fix`, `docs` (plans and drafts too), `refactor`, `test`, `perf`, `build`, `ci`, and `chore` for upkeep and releases. Another lowercase word is fine when it fits better. A branch with several kinds of work takes the type of its main result. A branch that is behind `main`, or that has a merge commit from `main` in it, is not ready for approval: rebase it, then run the checks again. The release workflow creates a tag and a GitHub release, not a commit, so it does not break the rule. The one exception is the first commit of the empty repository, because a pull request needs a `main` to merge into. It needs the owner's yes.

**Why:** The owner decided this on 2026-12-30. Each change is then reviewed on its own, and what is reviewed is what `main` will contain after the merge. On 2026-12-31 the owner replaced the single `feat/` prefix with a type that follows the work.

**How to apply:**

1. `git fetch origin && git switch -c <type>/<name> origin/main`
2. Commit when the owner asks, push the branch and open a pull request into `main`.
3. Before approval: `git fetch origin && git rebase origin/main`, then `git push --force-with-lease` on that branch only.
4. Merge the pull request on GitHub once its checks pass. Only the owner approves and merges.

`.github/workflows/pr.yml` fails a pull request that breaks the branch name or the rebase rule. It runs the `branch-check.sh` that is on `main`, so a change to the rule counts only after it is merged: until then every branch, the one that carries the change included, still needs `feat/`.
