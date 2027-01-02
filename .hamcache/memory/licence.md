---
name: licence
description: Open before you add a Go module or npm package, change the licence, or prepare the first release
type: decision
---
**Rule:** Pirap is licensed `MIT OR Apache-2.0`, the same pair as its sister project axum-autodoc. The texts are `LICENSE-MIT` and `LICENSE-APACHE`. The copyright holder is Jirapat Sukhonthapong (owner, 2026-12-30).
**Means:** The user of Pirap picks either licence. It covers the source, the docs and the app. Every package for download carries both texts and the licences of every Go module and npm package in the app.
**Why:** The owner accepted this pair on 2026-12-30 (Q87 of the plan).
**How to apply:** Do not add a library under GPL, AGPL or another licence that would bind the whole app without asking the owner. k6 is AGPL: Pirap runs the k6 that the user installed, and never includes it.
