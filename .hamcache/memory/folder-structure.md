---
name: folder-structure
description: Open before you create, move or name a folder, crate, component, screen, icon, language file, script or test
type: decision
---

**Rule:** Folders follow the monorepo of IBM Carbon (`carbon-design-system/carbon`). The code stays Hexagonal. One thing has one folder that holds everything about it, and the layer of a package is a rule that a test checks, not a folder name (owner, 2026-12-31).

**State:** The move is unit 0 of phase 2 (`phases/02-request.html`), before every other unit. While `crates/` still exists at the root, the move has not landed: work with the old folders, and do not make a new crate, component or screen before it. The session that lands the move deletes this paragraph and the "Before the move" column.

**Means:** Put a new file here:

| What | Where | Before the move |
| --- | --- | --- |
| Rules and types without I/O | `packages/domain` | `crates/domain` |
| Use cases and ports | `packages/application` | `crates/application` |
| An adapter: files, network, scripts, import, terminal, MCP | `packages/<name>`, one package for each outside system | `crates/<name>` |
| An icon (`.svg`) or another picture that the app shows | `packages/icons/assets/icons`, `packages/icons/assets` | `crates/ui/assets/icons`, `crates/ui/assets` |
| Colours, gradients, light and dark | `packages/themes` | `crates/ui/src/theme` |
| Words in each language, dates, numbers | `packages/text` | `crates/ui/languages`, `crates/ui/src/text` |
| A component that knows nothing about Pirap's use cases | `packages/components/src/<component>/mod.rs`, exported from `lib.rs` | `crates/ui/src/parts` |
| A helper of components that is not a component by itself, such as a focus ring, the place of a popup or styled words | `packages/components/src/utilities` | `crates/ui/src/parts` |
| A screen, with its view, `model`, `desk` and draft `states` | `packages/ui/src/screens/<screen>/` | split over `screens`, `model`, `desk`, `dev` in `crates/ui/src` |
| The frame: left rail, top bar, Footer | `packages/ui/src/shell` | `crates/ui/src/shell.rs`, `parts` |
| What controls the whole window and belongs to no single screen, such as sessions and running work | `packages/ui/src/desk`, `window.rs`, `actions.rs` | the same names in `crates/ui/src` |
| The list of draft states and the helpers that several states share | `packages/ui/src/dev` | the same names in `crates/ui/src` |
| Something that several screens use | `packages/ui/src/shared` | `crates/ui/src/model`, `screens` |
| The app binary, the wiring, and small ports of macOS such as the clock and the clipboard | `packages/pirap` | `crates/pirap` |
| A test of one package | `packages/<name>/tests/<subject>.rs` | `crates/<name>/tests` |
| A test that crosses packages | `e2e/tests/<subject>.rs` | `crates/e2e/tests` |
| A fake of a port | `packages/application/src/testing` | `crates/application/src/testing` |
| A helper that several tests share | `tests/common/` of the package, `e2e/tests/support/` | the same names in `crates/` |
| A row of the performance gate | `e2e/examples/perf/`, or `packages/ui/src/perf` when it needs the window; its budget in `tasks/perf-budgets.json` | the same names in `crates/`, `scripts/` |
| A script for the repository or CI | `tasks/` | `scripts/` |

- `packages/` is flat. Do not add `adapters/`, `core/` or another folder between it and a package.
- `icons`, `themes`, `text` and `components` may use `domain`, never `application` or an adapter. `components` may use the other three. Only `ui`, `pirap` and the tests in `e2e` may use these four.
- A component that needs `application`, a `Command` or a menu is not a component: it goes to `ui/src/shared` or its screen.
- Do not make an empty folder because Carbon has one. `config/` and `examples/` start with their first real content.
- `docs/` is the public site, `packaging/` holds what goes into the app bundle, and `prototype/` holds throwaway work. They stay where they are. Notes for contributors go in the README of the package.

**Why:** The owner asked for Carbon's structure on 2026-12-31 so that files stop landing in the wrong place. Carbon keeps its packages flat and writes the layers down (`docs/package-structure.md`), and gives each component a folder of its own. Pirap takes Carbon's names for the folders at the root. Inside a package, Cargo's layout wins (`tests/`, not `__tests__/`). The names `packages/` and `tasks/` are Claude's reading of that request (Q137 of the plan), which the owner can still change.

**How to apply:**

1. Find the row above. When none fits, ask the owner before you add a folder at the root, in `packages/` or directly in `packages/ui/src`.
2. A new package needs its row in the layer table of `packages/README.md`, its own `README.md`, and a rule in `e2e/tests/layers.rs`.
3. After the move, `cargo test -p pirap-e2e --test folders --test layers` fails on a file in the wrong place. Change the rule in the test, this file and the table together, never one alone.
