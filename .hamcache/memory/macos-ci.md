---
name: macos-ci
description: Open when a CI job on macOS is cancelled, fails or is skipped on main, or when you write a test that waits or measures time
type: gotcha
---

**Rule:** A macOS job of CI that was cancelled after 15 minutes never ran: start it again. One that failed is a real failure, most often a test that depends on how fast the computer is. Fix the test so that it waits for the event itself.

**Means:** The runner of GitHub has few and slow cores, so threads and programs beside each other finish in another order than on a Mac at a desk. Running the tests under load here does not show every such test: on 2027-01-02 the whole suite passed three times under load, and CI had failed eight tests in four files. A cancelled job has the note "The job was not acquired by Runner of type hosted", which says that GitHub had no free Mac.

**Why:** Version 0.2.0 needed five tries of CI before its merge. In three of them a job got no Mac, and in three a test failed: scripts left behind by one test used up the room of the next, a `post-commit` hook was faster than the release of `index.lock`, two answers came in the other order, and a page left before its form was sent.

**How to apply:**

1. Read the note of the job before you look for a bug: `gh run view <id>`. For a cancelled one: `gh run rerun <id> --failed`.
2. To prove the cause of a failure, slow the suspected step on purpose, such as a longer poll in the code, and see the test fail every time. Then see the repaired test pass with the same delay.
3. A limit on time that a person feels stays as it is. Take out only the delay that the computer itself adds, as `stopped_in` in `packages/script/tests/sandbox.rs` does.
4. After a merge, the CI of `main` runs the Rust tests only when `tasks/ci_scope.py` cannot prove that the same files passed in full in the pull request. Its step "Tell whether the code needs its tests" prints the reason. A new dependency, a new toolchain or a change of `ci.yml` always runs everything, because only a run on `main` fills the cache that every branch reads. So does a pull request from a fork, whose runs are not trusted.
