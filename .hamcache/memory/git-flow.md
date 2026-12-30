---
name: git-flow
description: Open before any commit, branch, push, PR, approval, merge or release
type: decision
---

**Rule:** `main` changes only when a pull request is merged into it. All other work happens on a branch named `feat/<name>`, and that branch is rebased onto the latest `main` before the pull request is approved.

**Means:** Nobody pushes to `main`, a one-line fix or a docs change included. Every kind of work uses the `feat/` prefix: features, fixes, docs, releases and the build phases (such as `feat/phase-1-workspace`). A branch that is behind `main`, or that has a merge commit from `main` in it, is not ready for approval: rebase it, then run the checks again. The release workflow creates a tag and a GitHub release, not a commit, so it does not break the rule. The one exception is the first commit of the empty repository, because a pull request needs a `main` to merge into. It needs the owner's yes.

**Why:** The owner decided this on 2026-12-30. Each change is then reviewed on its own, and what is reviewed is what `main` will contain after the merge.

**How to apply:**

1. `git fetch origin && git switch -c feat/<name> origin/main`
2. Commit when the owner asks, push the branch and open a pull request into `main`.
3. Before approval: `git fetch origin && git rebase origin/main`, then `git push --force-with-lease` on that `feat/` branch only.
4. Merge the pull request on GitHub once its checks pass. Only the owner approves and merges.

`.github/workflows/pr.yml` fails a pull request that breaks the branch name or the rebase rule.
