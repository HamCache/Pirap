# Pirap (พิราบ)

A Postman-like desktop app for calling and testing APIs on macOS, Windows and Linux, planned in Go with Wails v3, React and TypeScript. The user picks a workspace folder, and everything is stored as files in that folder.

Status: **phase 0 is built, and the owner still has to accept its look (gate T3). Phase 1 is next.** On 2027-01-02 the owner dropped the Rust version, started again from phase 0, and ordered every phase built in plan order, each with its own pull request (Q962). `prototype/wails-lab` holds the throwaway trial of phase 0, and no code of the app exists yet.

## Where things are

- `.hamcache/history/pirap-api-client/plan.html`: main plan, every decision, the test gates, and the one table of proposed tools (`#stack`)
- `.hamcache/history/pirap-api-client/phases/`: one plan per phase, 0 to 8, done one at a time. Phase 7 (Mock Server) comes right after phase 3, then 4, 5, 6 and 8 (AI in the app)
- `.hamcache/history/pirap-api-client/drafts/`: screen drafts (HTML), the reference for the UI
- `.hamcache/history/pirap-docs-site/`: plan of the documentation site
- `.hamcache/design/`: color system and app icon
- `.hamcache/memory/GLOSSARY.md`: terms used in this project
- `docs/`: the English documentation site (VitePress, Bun), published at pirap.hamcache.work on every push to `main`
- `tasks/`: scripts for the repository and CI
- `prototype/wails-lab/`: the trial of phase 0, never imported by the app. Its checks are `./bench.sh`, `./probe.sh` and `bunx playwright test`
- `CHANGELOG.md`: the site reads its version from here. No version is released
- `README.md` (English, default) and `README.th.md` (Thai): change both together

Code will go in `packages/`, `e2e/` and `build/`, as `.hamcache/memory/folder-structure.md` says. Do not create them before their phase starts.

## Commands

- Everything CI checks: `./tasks/check.sh` (the branch script's tests, and the site, where a dead link fails the build). It needs Bun. Each phase adds its own checks to it
- Site: `cd docs && bun install && bun run build`, then `bun run preview`
- Branch before a pull request: `./tasks/branch-check.sh "$(git branch --show-current)"`

## Rules

- The owner chose Go, Wails v3, React, TypeScript, Base UI with Tailwind CSS, Monaco, Sobek, AI SDK, golangci-lint, oxlint and oxfmt. Every other tool is a proposal until the owner picks it.
- JavaScript packages: Bun only, each at the newest version that passes the npm audit. `./tasks/packages-check.sh` checks it.
- Hexagonal Architecture: `packages/domain` must not call UI, network or file code, `packages/application` must not depend on an adapter, and the UI reaches Go only through Wails services.
- A page that Pirap did not write never goes in an iframe of the main window: Wails lets an embedded iframe reach the bound Go methods.
- Every release is built for macOS, Windows and Linux. Gates must pass on macOS. On Windows and Linux, CI builds, installs, opens and tests the app; a failed build blocks the release, and a failed test goes on the Install page as a known problem. Nobody tries those two by hand, so they rely on the community. Code for one system goes in an adapter, and a file name, path or key that works on only one of them is a bug.
- Secret values live only in `*.secret` files, which stay out of git. They must never appear in history, logs, drafts, exports or MCP answers. The keys of the app itself, which are the MCP token and the API keys of AI providers, live in the credential store of the system, or in the fallback file of Q945 and Q429, never in the workspace.
- Values set by scripts live in `*.local`, which stays out of git. They go into YAML only when the user saves them to the Environment.
- Pirap writes to the workspace's git only when the user presses git init, switch branch, stage, unstage or Commit. Never push, force a switch, amend, skip a hook, or overwrite files the user has edited.
- NFT in this project means Non-Functional Test.
- Start the next phase only when every test gate of the previous phase has passed on macOS and the build passes on all three systems.
- Change the UI draft before changing the UI.
- A docs page about a feature keeps `planned: <phase>` in its frontmatter until that phase is released. Then compare the page with the built app, correct it, and replace its pictures: they are design drafts or come from the earlier prototype.
- Commit or push only when the owner asks.

## Git

- `main` changes only by merging a pull request. Never push to it. The first commit of the restart was the one exception.
- Do all other work on a `<type>/<name>` branch and open a pull request into `main`. The type says what the work is: `feat`, `fix`, `docs`, `chore`, `refactor`, `test`, or another lowercase word that fits.
- Rebase the branch onto the latest `main` before the pull request is approved: `./tasks/branch-check.sh` must pass, and GitHub requires its check `branch`. Only the owner approves and merges.
- Split a large branch into one small branch for each piece of work. Rebase each onto the large one, then bring it in with `git merge --no-ff -m "merge(<scope>): <what it does>"`. The lines of the graph never cross, and `main` is never merged into a branch.
- A pull request that changes the app raises the version (`Major.Minor.Patch`) and starts its title and merge commit with it: `[v0.1.1] Some message`. Plans, memory, docs and CI alone take no version.

@.hamcache/memory/MEMORY.md
