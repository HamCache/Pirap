# Pirap (พิราบ)

A Postman-like desktop app for calling and testing APIs, written in Rust with gpui-kit on macOS. The user picks a workspace folder, and everything is stored as files in that folder.

Status: Phase 0 (a throwaway prototype) is merged, and Phase 1 is next. There is no app code yet. Write app code only after the owner says to start.

## Where things are

- `.hamcache/history/pirap-api-client/plan.html`: main plan, every decision, and the test gates
- `.hamcache/history/pirap-api-client/phases/`: one plan per phase, 0 to 6, done one at a time in order
- `.hamcache/history/pirap-api-client/drafts/`: screen drafts (HTML), the reference for the UI
- `.hamcache/design/`: color system and app icon
- `.hamcache/memory/GLOSSARY.md`: terms used in this project
- `prototype/glass-lab/`: throwaway Phase 0 prototype (glass, editor, Flow canvas, isolated webview)
- `docs/`: the English documentation site (VitePress, Bun), published at pirap.hamcache.work
- `README.md` (English, default) and `README.th.md` (Thai): change both together
- `CHANGELOG.md`: a user-visible change gets a line under `## [Unreleased]`; the site reads its version from here

## Commands

- Prototype: `cd prototype/glass-lab && cargo test`, then `cargo run --release -p glass-lab -- --backdrop`; its gates are T1 to T5 in `phases/00-glass-lab.html`
- Docs: `cd docs && bun install && bun run build` (a dead link fails the build), then `bun run preview`
- Release check: `./scripts/release-check.sh <version>` fails until `Cargo.toml` and `CHANGELOG.md` agree
- DMG: `./scripts/package-dmg.sh <version>` packs the two release binaries; the Release workflow runs it and attaches the file to a GitHub release

## Rules

- Hexagonal Architecture: `crates/domain` must not call UI, network or file code, and `crates/application` must not depend on an adapter.
- Secret values live only in `*.secret` files, which stay out of git. They must never appear in history, logs, drafts, exports or MCP answers.
- Values set by scripts live in `*.local`, which stays out of git. They go into YAML only when the user saves them to the Environment.
- The workspace's git is read-only: never checkout, commit, or overwrite files the user has edited.
- NFT in this project means Non-Functional Test.
- Start the next phase only when every test gate of the previous phase has passed.
- Change the UI draft before changing the UI.
- The images in `docs/` and the READMEs are design drafts. When a phase is built, replace its images and captions with screenshots of the real app, and remove `planned` from its pages.
- Commit or push only when the owner asks.

## Git

- `main` changes only by merging a pull request. Never push to it.
- Do all other work on a `feat/<name>` branch and open a pull request into `main`.
- Rebase the branch onto the latest `main` before the pull request is approved: `./scripts/branch-check.sh "$(git branch --show-current)"` must pass. Only the owner approves and merges.

@.hamcache/memory/MEMORY.md
