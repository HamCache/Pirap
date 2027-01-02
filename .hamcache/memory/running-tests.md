---
name: running-tests
description: Open before you run tests, or when the tests take long
type: decision
---

**Rule:** While you work, run only the tests of what you change. Run the whole `./tasks/check.sh` once, when the code is final.

**Means:** After each edit or each finding of a review, one test file is enough, such as `cargo test -p pirap-e2e --test git_commit`. Put all the fixes of a review together, then run the whole check one time. A run of the whole check counts only for the code that it ran on, so an edit after it makes it run again: finish every edit first, `CHANGELOG.md` and the documents too. Never take a test out to save time.

**Why:** On 2027-01-02 a fix of a few lines took more than an hour, because the whole check, 9 to 16 minutes each time, was started four times while the code still changed. The owner asked why it took so long and asked for this rule.

**How to apply:**

1. `./tasks/check.sh` runs the tests through `tasks/run_tests.py`, which builds them with cargo and runs several test files at once. On a Mac with 10 cores all 3,407 tests ran in 255 seconds, and in 552 one file after the other. This is without the build.
2. It runs one file at once for each 3 cores. `TESTS_AT_ONCE=1 ./tasks/check.sh` runs one after the other, to see whether a failure comes from tests that disturb each other. A GitHub runner with 3 cores runs one at a time, so CI is not faster.
3. It prints the slowest files at the end, and keeps the times in `target/test-times.json` to start the slowest first.
4. `cargo-nextest` was not taken: it starts a program for each test, and the tests of `packages/script` share locks inside one program.
