---
name: running-tests
description: Open before you run tests, or when the tests take long
type: decision
---
**Rule:** While you work, run only the tests of what you change. Run the whole `./tasks/check.sh` once, when the code is final.
**Means:** After each edit or each finding of a review, the tests of one package are enough. Put all the fixes of a review together, then run the whole check one time. A run of the whole check counts only for the code that it ran on: finish every edit first, the documents too. Never take a test out to save time.
**Why:** On 2027-01-02 a fix of a few lines took more than an hour in the Rust version, because the whole check was started four times while the code still changed. The owner asked for this rule.
**How to apply:** `go test ./packages/<name>/...` for Go, and the test script of the one package for TypeScript. `./tasks/check.sh` checks only the branch script and the site until phase 1 adds the tests of the app.
