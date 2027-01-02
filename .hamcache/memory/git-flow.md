---
name: git-flow
description: Open before any commit, branch, push, PR, approval, merge or release
type: decision
---

**Rule:** `main` changes only when a pull request is merged into it. All other work happens on a branch named `<type>/<name>`, and that branch is rebased onto the latest `main` before the pull request is approved. A large branch is made of small ones, one for each piece of work. Each is rebased onto the large branch before it joins, and joins with a merge commit of its own, so the graph shows the pieces and no lines cross.

**Means:** Nobody pushes to `main`, a one-line fix or a docs change included. The type says what the work is, with the same words as the commit messages: `feat` for new behavior and the build phases (such as `feat/phase-1-workspace`), `fix`, `docs` (plans and drafts too), `refactor`, `test`, `perf`, `build`, `ci`, and `chore` for upkeep and releases. Another lowercase word is fine when it fits better. A branch with several kinds of work takes the type of its main result. A branch that is behind `main`, or that has a merge commit from `main` in it, is not ready for approval: rebase it with `git rebase --rebase-merges`, then run the checks again. A piece of work, such as the part of one builder or the fixes after one review, gets its own branch and comes in with `git merge --no-ff`. The merge adds no changes of its own: its files are those of the piece. A change of one or two commits can go on the large branch without a merge. The release workflow, which phase 1 adds, creates a tag and a GitHub release, not a commit, so it does not break the rule. The one exception is the first commit of the empty repository, because a pull request needs a `main` to merge into. It needs the owner's yes. The owner gave it for the restart in Go on 2027-01-02, for that one commit.

**Why:** The owner decided this on 2026-12-30. Each change is then reviewed on its own, and what is reviewed is what `main` will contain after the merge. On 2026-12-31 the owner replaced the single `feat/` prefix with a type that follows the work. On 2027-01-01 the owner asked to rebase before every merge, because crossing lines in the graph do not look good, and for small branches, because one long line of commits hides the pieces. On 2027-01-02 the owner asked why the second of two pull requests was not rebased right after the first was merged, and wants that from now on.

**How to apply:**

1. `git fetch origin && git switch -c <type>/<name> origin/main`
2. Commit when the owner asks, push the branch and open a pull request into `main`.
3. Before approval: `git fetch origin && git rebase origin/main`, then `git push --force-with-lease` on that branch only.
4. To bring a piece into the work branch: `git rebase <work branch> <piece>`, run the checks, then on the work branch `git merge --no-ff -m "merge(<scope>): <what it does>" <piece>`, with the line `Branch: <piece>` in the body, and delete the piece. `./tasks/branch-check.sh <work branch>` must pass before the branch is pushed.
5. Merge the pull request on GitHub once its checks pass. Only the owner approves and merges.
6. With several pull requests to merge in order, rebase the next one as soon as the one before it is merged, and push it. Do not wait for the release or for the CI of `main`: its checks then run in that time.

`.github/workflows/pr.yml` fails a pull request that breaks the branch name or the rebase rule, and GitHub does not merge without that check, which is named `branch`. It runs the `branch-check.sh` that is on `main`, so a change to the rule counts only after it is merged.
