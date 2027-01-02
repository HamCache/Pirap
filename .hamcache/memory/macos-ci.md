---
name: macos-ci
description: Open when a CI job on macOS is cancelled or fails, or when you write a test that waits or measures time
type: gotcha
---
**Rule:** A macOS job of CI that was cancelled after 15 minutes never ran: start it again. One that failed is a real failure, most often a test that depends on how fast the computer is. Fix the test so that it waits for the event itself.
**Means:** The same goes for a Windows or Linux job. The runner of GitHub has few and slow cores, so work that runs side by side finishes in another order than on a Mac at a desk. A cancelled job has the note "The job was not acquired by Runner of type hosted", which says that GitHub had no free Mac.
**Why:** One release of the Rust version needed five tries of CI. In three of them a job got no Mac, and in three a test failed because of its timing.
**How to apply:**
1. Read the note of the job before you look for a bug: `gh run view <id>`. For a cancelled one: `gh run rerun <id> --failed`.
2. To prove the cause of a failure, slow the suspected step on purpose and see the test fail every time. Then see the repaired test pass with the same delay.
3. A limit on time that a person feels stays as it is.
