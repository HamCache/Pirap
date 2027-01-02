# Pirap (พิราบ)

A Postman-like desktop app for calling and testing APIs, written in Rust with gpui-kit on macOS. The user picks a workspace folder, and everything is stored as files in that folder.

Status: Phase 1 (workspace, git, Environment, secrets, History) is released, first as version 0.1.0, and phase 2 (requests and scripts) as version 0.2.0. Phase 3 (import, export and realtime) comes next. Start a phase only after the owner says so.

## Where things are

- `.hamcache/history/pirap-api-client/plan.html`: main plan, every decision, and the test gates
- `.hamcache/history/pirap-api-client/phases/`: one plan per phase, 0 to 8, done one at a time. Phase 7 (Mock Server) comes right after phase 3, then 4, 5, 6 and 8 (AI in the app)
- `.hamcache/history/pirap-api-client/drafts/`: screen drafts (HTML), the reference for the UI
- `.hamcache/design/`: color system and app icon
- `.hamcache/memory/GLOSSARY.md`: terms used in this project
- `packages/`: the app, one folder for each crate. Read `packages/README.md` and the README of the package before you change it
- `e2e/`: tests that cross packages, and the tests that keep every file in its place
- `tasks/`: scripts for the repository and CI
- `packaging/`: `Info.plist`, the icon and licence texts for the app bundle
- `prototype/glass-lab/`: throwaway Phase 0 prototype (glass, editor, Flow canvas, isolated webview)
- `docs/`: the English documentation site (VitePress, Bun), published at pirap.hamcache.work
- `README.md` (English, default) and `README.th.md` (Thai): change both together
- `CHANGELOG.md`: a user-visible change gets a line under `## [Unreleased]`; the site reads its version from here

## Commands

- Everything CI checks: `./tasks/check.sh` (fmt, clippy, tests, licences, docs site). It needs Bun; `./tasks/check.sh docs` is enough when only documents changed
- While you work, run only the tests of what you change: `cargo test -p <package> --test <file>`. Run the whole `./tasks/check.sh` once, when the code is final
- Performance gate: `./tasks/perf.sh` with nothing else running; budgets are in `tasks/perf-budgets.json`
- App to look at: `./tasks/dev-app.sh` builds `target/Pirap Dev.app` and prints how to open it behind other windows
- Pictures of the docs and READMEs: `./tasks/doc-shots.sh` draws them from the app, off screen. It needs `cwebp`. Run it after a screen changes
- Prototype: `cd prototype/glass-lab && cargo test`, then `cargo run --release -p glass-lab -- --backdrop`; its gates are T1 to T5 in `phases/00-glass-lab.html`
- Docs: `cd docs && bun install && bun run build` (a dead link fails the build), then `bun run preview`
- Release check: `./tasks/release-check.sh <version>` fails until `Cargo.toml` and `CHANGELOG.md` agree
- DMG: `./tasks/package-dmg.sh <version>` packs the two release binaries; the Release workflow runs it and attaches the file to a GitHub release

## Rules

- Hexagonal Architecture: `packages/domain` must not call UI, network or file code, and `packages/application` must not depend on an adapter.
- Secret values live only in `*.secret` files, which stay out of git. They must never appear in history, logs, drafts, exports or MCP answers.
- Values set by scripts live in `*.local`, which stays out of git. They go into YAML only when the user saves them to the Environment.
- Pirap writes to the workspace's git only when the user presses git init, switch branch, stage, unstage or Commit. Never push, force a switch, amend, skip a hook, or overwrite files the user has edited.
- NFT in this project means Non-Functional Test.
- Start the next phase only when every test gate of the previous phase has passed.
- Change the UI draft before changing the UI.
- Pictures of released features come from `./tasks/doc-shots.sh`; the others in `docs/` are design drafts. When a phase is built, add its pictures to that script, and replace the captions, the `planned` lines and the `<Planned>` notes of its pages. Then compare every page that names the feature with the built app, and correct the page where they differ: pages of later phases are written from the plan.
- Commit or push only when the owner asks.

## Git

- `main` changes only by merging a pull request. Never push to it.
- Do all other work on a `<type>/<name>` branch and open a pull request into `main`. The type says what the work is: `feat`, `fix`, `docs`, `chore`, `refactor`, `test`, or another lowercase word that fits.
- Rebase the branch onto the latest `main` before the pull request is approved: `./tasks/branch-check.sh "$(git branch --show-current)"` must pass. Only the owner approves and merges.
- Split a large branch into one small branch for each piece of work. Rebase each onto the large one, then bring it in with `git merge --no-ff -m "merge(<scope>): <what it does>"`. The lines of the graph never cross, and `main` is never merged into a branch.
- A pull request that changes the app raises the version (`Major.Minor.Patch`) and starts its title and merge commit with it: `[v0.1.1] Some message`. Plans, memory, docs and CI alone take no version.

@.hamcache/memory/MEMORY.md
