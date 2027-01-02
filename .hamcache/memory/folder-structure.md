---
name: folder-structure
description: Open before you create, move or name a folder, package, component, screen, icon, language file, script or test
type: decision
---
**Rule:** Folders follow the monorepo of IBM Carbon (`carbon-design-system/carbon`). The code stays Hexagonal. One thing has one folder that holds everything about it, and the layer of a package is a rule that a test checks, not a folder name (owner, 2026-12-31; kept for Go and React on 2027-01-02).
**Means:** Put a new file here:

| What | Language | Where |
| --- | --- | --- |
| Rules and types without I/O | Go | `packages/domain` |
| Use cases and ports | Go | `packages/application` |
| An adapter: files, network, scripts, import, load, mock, terminal, MCP | Go | `packages/<name>`, one package for each outside system |
| The app binary, the wiring and the Wails services | Go | `packages/pirap` |
| An icon or another picture that the app shows | TypeScript | `packages/icons` |
| Colours, gradients, light and dark | TypeScript | `packages/themes` |
| Words in each language, dates, numbers | TypeScript | `packages/text` |
| A component that knows nothing about Pirap's use cases | TypeScript | `packages/components/src/<component>/`, exported from `index.ts` |
| A screen, with its view, state and draft states | TypeScript | `packages/ui/src/screens/<screen>/` |
| The frame: left rail, top bar, Footer | TypeScript | `packages/ui/src/shell` |
| Something that several screens use | TypeScript | `packages/ui/src/shared` |
| A test of one package | both | beside the file it tests |
| A test that crosses packages | Go | `e2e/` |
| A script for the repository or CI | any | `tasks/` |
| What goes into the app bundle, and the version number | config | `build/` (Wails) |

- `packages/` is flat. Do not add `adapters/`, `core/` or another folder between it and a package.
- `domain` imports no I/O. `application` imports no adapter. Only `pirap` imports Wails. Only `ui` calls the Wails services; `icons`, `themes`, `text` and `components` do not.
- Do not make an empty folder because Carbon has one.
- `docs/` is the public site, and `prototype/` holds throwaway work.

**Why:** The owner asked for Carbon's structure on 2026-12-31 so that files stop landing in the wrong place, and confirmed the names `packages/` and `tasks/` on 2027-01-01 (Q137 of the plan). On 2027-01-02 the owner compared `packages/` with the `cmd/` and `internal/` of Go, `app/` and `src/`, and kept `packages/`.
**How to apply:** Find the row above. When none fits, ask the owner before you add a folder at the root or in `packages/`. Phase 1 builds the tests `folders` and `layers` in `e2e/` that check this table. Until then a review checks it.
