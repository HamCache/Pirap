# Packages

`domain` holds the rules, `application` holds the use cases and the ports, and each adapter implements ports. `pirap` wires them together. `e2e/tests/layers.rs` fails when a package reaches past its layer.

| Package | Holds | May depend on |
| --- | --- | --- |
| `domain` | Types and pure functions, no I/O | The list in `layers.rs` |
| `application` | `App`, `session`, `save_guard`, `ports`, and the fakes in `testing` | `domain` and the list in `layers.rs` |
| `store` | Files, history, git, watcher, app settings | `application`, `domain` |
| `codec` | Import and export formats | `application`, `domain` |
| `net` | Requests over HTTP/1.1 and HTTP/2 | `application`, `domain` |
| `script` | The engine for `pm` scripts, on QuickJS | `application`, `domain` |
| `webview` | The page that a script made, in a locked WebKit view | `application`, `domain` |
| `icons` | Icons and pictures | `domain` |
| `themes` | Colours, gradients and fonts, light and dark | `domain` |
| `text` | Words in every language, dates and numbers | `domain` |
| `components` | Building blocks of the screens | `icons`, `themes`, `text`, `domain` |
| `ui` | The window and its screens | `components`, `icons`, `themes`, `text`, `application`, `domain` |
| `pirap` | The binary and the wiring | Everything but `e2e` |
| `e2e` | Tests that cross packages, in `e2e/` at the root | Everything |

Each package has a README with what to know before you change it. `packages/` is flat: the layer of a package is a row of this table, not a folder.

## Performance

`./tasks/perf.sh` is gate T18. It measures release builds and fails when a row is over its budget or has no measurement. The result goes to `target/perf/report.json`.

- The budgets are in `tasks/perf-budgets.json`. `judge` names the number that must fit: `median`, `p95` or `worst`.
- To add a row, add its budget, then a function to `ROWS` in `e2e/examples/perf/rows.rs`. Run one row with `target/release/examples/perf make <folder>` and `measure <folder> <row>`.
- The rows of the window come from the app: `pirap --perf <workspace>`, built with a feature named `perf`. It prints one JSON object to stdout, with a list of samples for `window_frame`, `window_first_content`, `window_memory` and `window_idle_cpu`, in the units of the budgets. `PIRAP_DATA_DIR` points at a throwaway folder.

## Check

`./tasks/check.sh` runs everything CI runs. A new dependency of `domain` or `application` also needs a line in `layers.rs`. A new package needs its own README, and a row in the table above. When it uses gpui, add it to `needs_the_window` in `tasks/check.sh`.
