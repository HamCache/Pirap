# Crates

`domain` holds the rules, `application` holds the use cases and the ports, and each adapter implements ports. `pirap` wires them together. `crates/e2e/tests/layers.rs` fails when a crate reaches past its layer.

| Crate | Holds | May depend on |
| --- | --- | --- |
| `domain` | Types and pure functions, no I/O | The list in `layers.rs` |
| `application` | `ports`, `save_guard`, and the fakes in `testing` | `domain` and the list in `layers.rs` |
| `store` | Files, history, git, watcher, app settings | `application`, `domain` |
| `codec` | Import and export formats | `application`, `domain` |
| `ui` | Windows and text in every language | `application`, `domain` |
| `pirap` | The binary and the wiring | Everything but `e2e` |
| `e2e` | Tests that cross crates | Everything |

## Main types in `domain`

| Type | What to know |
| --- | --- |
| `DocPath` | A checked path under `pirap/`. Its place decides the `DocKind`. `secret_file()` and `local_file()` name the files beside it, and `from_any_file()` goes back. |
| `Document` | Use `read_file` and `write_file` for YAML: they handle the `pirap: 1` line. The serde derive is for drafts. Unknown fields stay in `extra`. |
| `Variable` | `Plain` or `Secret`. A file that has a value beside `secret: true` does not load. |
| `SecretMap`, `LocalMap` | The contents of `*.secret` and `*.local`. `SecretValue` prints `***`; only `expose()` gives the value. |
| `LookupScope` | Finds a variable: run, Environment, Flow, folders, Collection, global. |
| `BranchKey` | `directory_name()` is the folder under `drafts/`. A very long name becomes a hash, so read the branch from the `Draft` inside. |
| `HistoryEntry`, `StoredEntry` | Write the first, read the second. `StoredEntry::redact` is the only way to its text. |
| `secret_guess::guess` | Gives the exact parts of a value that look secret, and why. `guess_in_text` is for text that has no name. |
| `env_file` | What an import read, how it differs from an Environment (`import_rows`, `source_changes`), and what an export writes (`export_rows`). |
| `Redactor` | The only maker of `RedactedText`. Give it every secret of the workspace. |
| `Lanes` | Places commits in the git graph. Keep it between pages. |
| `FormatVersion` | Check `is_readable()` before you read the rest of a file. |

## Ports in `application`

`Workspaces` opens a folder and gives an `OpenWorkspace` with a `DocumentStore`, `HistoryStore`, `GitReader` and `Watcher`. `AppStore`, `EditorOpener`, `Clock` and `IdSource` belong to the app. `EnvironmentFiles` reads and writes `.env` and the other Environment formats: it takes text, and never runs or opens anything.

- `save` takes the hash that was read. `None` means a new file. When the file changed, the answer is `Conflict` with the hash on disk; pass that hash to overwrite after the user chose.
- `save` takes changes to secrets, not the whole map. Write `set` before the YAML and `remove` after it, so a crash loses nothing.
- `save` takes a `Cleared<Document>`, which only `save_guard::clear` makes.
- `StoreError::Parse` has a line and no text. Errors of `serde-saphyr` print the source, so never log or show them: the file may hold a secret.
- `append` answers `WaitingForSpace` when the disk is full and keeps the entry. `write_waiting` tries again.
- `prune` writes its own `HistoryPruned` entry with the stamp it is given. Keep lines it cannot read as they are.
- Dropping the `WatchHandle` stops the watch.
- `commits(0, n)` takes a new picture of the repository. Later pages continue that picture, so start again from 0 after `RefsChanged`.
- `settings_problem` says that `load_settings` gave defaults because the file cannot be read. Prune no history while it answers `Some`.
- `preview_prune` answers what `prune` would remove. `search` looks only at text the `Redactor` leaves visible.
- `StoredEntry::cut_from` is the size in bytes before an entry over 1 MB was cut.

Tests use the fakes: `pirap-application = { workspace = true, features = ["testing"] }`.

## Files in `store`

`FolderWorkspaces` opens a workspace and wires the parts below. `AppFolder` holds the settings.

- Every write or delete of a `.yaml`, `.secret` or `.local` file goes through `WorkspaceFolder::replace` or `remove`. They call `OwnWrites::record` with the `Arc<OwnWrites>` that the `WorkspaceWatcher` has, so Pirap's own saves are not reported as outside changes.
- `RepositoryReader::new` gets the exact lines that `RepositoryRules` appends to the repository's `.gitignore`.
- `WorkspaceFolder::protect` runs before every private write. It keeps `pirap/.gitignore` complete, also after a branch switch or `git clean`.
- A symbolic link under `pirap/` is refused, for reads and writes.
- `Formats` upgrades the text of an older file in memory. The file changes at the next save. To add format 2, raise `FormatVersion::CURRENT` and add a step to `UPGRADES`; the build fails until both agree.
- Tests replace the disk through `FileOptions::disk`, for a full disk or a kill inside a write.

## Check

`./scripts/check.sh` runs everything CI runs. A new dependency of `domain` or `application` also needs a line in `layers.rs`.
