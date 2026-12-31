---
name: licence
description: Open before you add a crate, create Cargo.toml, change the licence, or prepare the first release
type: decision
---

**Rule:** Pirap is licensed `MIT OR Apache-2.0`, the same pair as its sister project axum-autodoc. The texts are `LICENSE-MIT` and `LICENSE-APACHE`. The copyright holder is Jirapat Sukhonthapong, named in `LICENSE-MIT`, both READMEs, `packaging/Info.plist` and the docs footer (owner, 2026-12-30).

**Means:** The user of Pirap picks either licence. It covers the source, the docs and the app. Every crate in the workspace says `license = "MIT OR Apache-2.0"`, and `scripts/release-check.sh` refuses a release when one does not. The DMG carries both texts.

**Why:** The owner accepted this pair on 2026-12-30 (Q87 of the plan). It matches axum-autodoc. The main crates of the plan allow it: `gpui` 0.3.0 and `gpui-kit` 1.2.0 are Apache-2.0, and `jellyflow-gpui-kit` 0.21.0 is MIT or Apache-2.0 (crates.io, 2026-12-30).

**How to apply:**

- Do not add a crate under GPL, AGPL or another licence that would bind the whole app without asking the owner.
- `scripts/licences.py` writes the licence texts of every crate and of the Rust standard library, and `scripts/package-dmg.sh` puts them in the DMG. A crate with no usable licence fails the packaging.
- `deny.toml` lists the licences a crate may have. BSL-1.0 is allowed because `gpui-kit` needs `xxhash-rust`.
