# Crates

`domain` holds the rules, `application` holds the use cases and the ports, and each adapter implements ports. `pirap` wires them together. `crates/e2e/tests/layers.rs` fails when a crate reaches past its layer.

| Crate | Holds | May depend on |
| --- | --- | --- |
| `domain` | Types and pure functions, no I/O | The list in `layers.rs` |
| `application` | `App`, `session`, `save_guard`, `ports`, and the fakes in `testing` | `domain` and the list in `layers.rs` |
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
| `Actor` | Who did it. `Pirap` is the app itself, for the automatic pruning. |
| `HistoryEntry`, `StoredEntry` | Write the first, read the second. `StoredEntry::redact` is the only way to its text. |
| `secret_guess::guess` | Gives the exact parts of a value that look secret, and why. `guess_in_text` is for text that has no name. `guess_in_file` is for the text of a whole file: it also takes the names in it, such as `password: value`, and leaves a hash or an id alone when its name says so. |
| `env_file` | What an import read, how it differs from an Environment (`import_rows`, `source_changes`), and what an export writes (`export_rows`). |
| `Redactor` | The only maker of `RedactedText`. Give it every secret of the workspace. |
| `Lanes` | Places commits in the git graph. Keep it between pages. |
| `FormatVersion` | Check `is_readable()` before you read the rest of a file. |

## Ports in `application`

`Workspaces` opens a folder and gives an `OpenWorkspace` with a `DocumentStore`, `HistoryStore`, `GitReader` and `Watcher`. `AppStore`, `EditorOpener`, `SecretClipboard`, `Clock` and `IdSource` belong to the app. Copy a secret only through `SecretClipboard`: it marks the text for clipboard managers and keeps it on this Mac. `EnvironmentFiles` reads and writes `.env` and the other Environment formats: it takes text, and never runs or opens anything.

- `save` takes the hash that was read. `None` means a new file. When the file changed, the answer is `Conflict` with the hash on disk; pass that hash to overwrite after the user chose. The file is compared again right before the rename, so only an edit between that look and the rename is lost.
- `save` takes changes to secrets, not the whole map. Write `set` before the YAML and `remove` after it, so a crash loses nothing.
- `save` takes a `Cleared<Document>`, which only `SaveGuard::pass` makes. `save_guard::clear` is for tests and exists only with the `testing` feature.
- `NotPrivate`, in `StoreError` and `HistoryError`, refuses a write of private values to `file` before anything changes. `file` starts at the workspace, so the user can pass it to `git rm --cached` when git tracks it.
- `confirmed_sources` holds the import sources this user agreed to read on this computer, as a hash of `ImportSource::key`. Read or watch no other source.
- `StoreError::Parse` has a line and no text. Errors of `serde-saphyr` print the source, so never log or show them: the file may hold a secret.
- `append` answers `WaitingForSpace` when the disk is full and keeps the entry. `write_waiting` tries again. At most 10,000 entries or 50 MB wait: the oldest stay, and `dropped` counts the rest.
- `prune` takes a `PruneRule`: the limits, an age in days, or everything. It writes its own `HistoryPruned` entry with the stamp it is given. Keep lines it cannot read as they are. `preview_prune` answers what `prune` would remove.
- Dropping the `WatchHandle` stops the watch. The last reference to a session can go away inside the watch sink, so the drop must not wait for the thread it runs on.
- `ExternalFiles` reads and writes files outside `pirap/`: the source of an import and the target of an export.
- `commits(0, n)` takes a new picture of the repository. Later pages continue that picture, so start again from 0 after `RefsChanged`.
- `load_settings` fails with `BrokenSettings` when the file cannot be read. `SettingsBook` then gives defaults and no history limits, so nothing is pruned. When a broken file is written again, `history_limits_need_an_answer` keeps automatic pruning off until the user sets or confirms the limits with `change_history_limits`. Ask when it is true.
- Settings of a newer format are never written: `save_settings` and `update_settings` fail with `NewerFormat`. Changes then stay in memory until the app quits, and nothing is pruned. `App::open` tells it once.
- `update_settings` reads the settings, applies a change and writes them, so a second process does not lose its own changes. The default body does this without a lock: a store on disk must do all three under its lock.
- `delete` with `PrivateFiles::Keep` leaves the `*.secret` and `*.local` beside the document. With `Remove` it fails with `NewerFormat`, before anything is removed, when one of them is of a newer format. `is_on_another_branch` asks the tips of the other local branches.
- `search` looks only at text the `Redactor` leaves visible.
- `StoredEntry::cut_from` is the size in bytes before an entry over 1 MB was cut.

Tests use the fakes: `pirap-application = { workspace = true, features = ["testing"] }`.

## Files in `store`

`FolderWorkspaces` opens a workspace and wires the parts below. `AppFolder` holds the settings.

- Every write or delete of a `.yaml`, `.secret` or `.local` file goes through `WorkspaceFolder::replace`, `replace_if`, `replace_after` or `remove`. They call `OwnWrites::record` with the `Arc<OwnWrites>` that the `WorkspaceWatcher` has, so Pirap's own saves are not reported as outside changes.
- `GitError::Unreadable` says which part cannot be read, in fixed words from `git::Part`. The errors of `gix` quote the repository, and a config line can hold a password, so never pass them on. A repository with reftables is refused by name; `inspect` answers `ErrorKind::Unsupported` for it.
- `RepositoryReader::new` gets the exact lines that `RepositoryRules` appends to the repository's `.gitignore`.
- `WorkspaceFolder::protect` runs before every private write. It keeps `pirap/.gitignore` complete, also after a branch switch or `git clean`.
- Every write with `FileReaders::OnlyTheOwner`, and every history entry, first asks `PrivacyCheck`: git must not track the file, in any spelling macOS takes for the same name, and the effective ignore rules must cover it. The answer is kept until the index, the config or an ignore file on the way changes. A call that writes the YAML before the private file must call `check_private` first.
- A symbolic link under `pirap/` is refused, for reads and writes. `locate` checks each folder, and `regular_file::open` with `Links::Refuse` opens the file: use it for every file under `pirap/`. It also refuses folders and pipes. History passes over such a name and takes the next number.
- An export is written in a new folder beside its target, `.pirap-export-…`, which holds a `.gitignore` with `*`. A kill can leave that folder and the secrets in it, and git still adds nothing. The next export to the same place removes it, and so does opening the workspace when the target was in its top folder. A folder whose `.gitignore` is missing or cut short holds no secret, and goes once it is a minute old.
- The watcher passes over links, folders and pipes, and hashes at most 5 MB of a file.
- A write or a discard of a draft in a newer format fails with `NewerFormat` and changes nothing. A draft that does not parse is copied to `<draft>.unreadable-<n>`, with its secrets beside it, before it is replaced.
- `settings.yaml` and `.state/state.yaml` follow the same rule: a newer format is refused and keeps every byte, and a file that does not parse is copied aside before the first write. After `save_state` answers `NewerFormat`, the session tells it once and keeps the tabs in memory.
- `FileDocuments` keeps the hash of each draft file that this session read or wrote. `save_draft` copies any other file to `<draft>.kept-<n>` first, with its secrets, and gives the name of the copy. A draft file names its writer, which is one run of drafts and not the whole session: a session starts a new run when it loads a draft it did not write, discards its own, or finds none on disk. A copy is replaced only by a later draft of the same run, and any other draft gets the next number. `discard_draft` leaves such a file and answers `LeftToAnotherSession`.
- A `*.secret` file under `drafts/` that belongs to no document is listed as unread, with its name, so nothing is saved until it is gone. Hidden files are passed over.
- `SourceRoot::find` decides where an import source may lead. A path that goes through a link inside the git worktree around the workspace, or inside the workspace when there is no git, must end inside it. A worktree that is the home folder, or holds it, does not count.
- When a repository does not set `core.precomposeUnicode`, `git_spellings` gives both spellings of a name with accents: the rules are written for both, and a file is private only when both are ignored.
- `Formats` upgrades the text of an older file in memory. The file changes at the next save. To add format 2, raise `FormatVersion::CURRENT` and add a step to `UPGRADES`; the build fails until both agree.
- `RepositoryChanges` reads with `gix` and writes with the user's git program. `GitProgram` finds it. An app that Finder starts has no `TERM` and a short `PATH`, so the login shell is asked once for its `PATH`, for at most 10 seconds; when it does not answer, the usual folders still count. `/usr/bin/git` counts only when `xcode-select -p` names a folder with a git, because without one it opens a dialog.
- A repository counts only when it is reached through a `.git` entry (`dot_git_only`). A clone can hold a folder with `HEAD`, `objects`, `refs` and a `config` that names programs, and git itself takes such a folder for a repository. Before each write, git is asked which one it would use, and nothing is written when it is not the one that was read. `GIT_DIR` is not set for this: it switches off git's check of the owner, and a hook that works in another repository would write to this one.
- `stage`, `unstage` and `commit` hold `index.lock` and work in a copy of the index, `pirap-commit-<pid>-<n>/index` in the git folder. The next write removes such a folder that is older than a day, but never a link or a folder with another file in it. `stage` and `unstage` put the copy in the place of the index when all went well. Another git that wants to commit, stage or switch in the meantime stops at the lock. The lock is marked, and held with `flock`, so one that a killed Pirap left is removed by the next write.
- In the copy for a commit, each file outside the workspace is as in the last commit, except a file that is in the way of the workspace's own folder: its removal goes with the commit. A commit that fails changes nothing. The lock goes as soon as the last commit moved, because a `post-commit` hook may want the index. What a hook changed in the copy, before or after the commit, goes into the real index. When nothing outside the workspace is staged and nobody changed the real index, the whole copy takes its place, with conflicts and sparse folders. Otherwise it follows entry by entry, and only an entry that nobody changed there. When it cannot follow, `index_is_behind` says so, in `HeadMoved` too.
- `ChangesError::HeadMoved` tells that the commit was made, but on another commit or branch than the checked one. A tool that moves them without `index.lock` can do that, such as `git update-ref` or `git switch -c`, and so can a `post-commit` hook that runs `git pull --rebase`. `our_commit.rs` finds our commit by what git printed, or by the reflog after a stop. A commit that it cannot prove to be ours is never reported as made as checked.
- A hook that works in another repository must run `unset GIT_INDEX_FILE` first, also when it makes that repository with `git init`. Otherwise git stops there with `Unable to create … index.lock` and changes nothing. In a linked worktree git sets `GIT_DIR` for hooks too, so there it takes `unset $(git rev-parse --local-env-vars)`.
- The watcher does not wait for the end of a lock with the mark of Pirap: Pirap never moves files of the worktree, so an edit during a long hook is told at once. It waits for the lock of another git.
- `GIT_TRACE2_EVENT` tells which hook or signing program ended a commit; the text of git is only the second choice.
- The watcher answers `WorktreeChanged` for a file of the workspace and for a new state of the index. `OwnIndex` knows the state that Pirap's own `stage` and `unstage` left, so those are not told twice.
- Tests replace the disk through `FileOptions::disk`, for a full disk or a kill inside a write.
- The screen follows an outside change within a second. `store/tests/watch.rs` and `e2e/tests/branch_switch.rs` hold it to that, but wait 10 seconds when `CI` is set, because a shared machine can stand still for longer. An event that is lost fails in both.

## Use cases in `application`

`App` holds the settings and opens a `WorkspaceSession`. The session owns the documents, drafts, tabs, branch and Environment of one workspace, and tells what changed with a `Notice`.

These calls only touch memory, so the UI thread can make them. `is_at_rest` tells whether every draft is written and no other disk work runs, such as a switch of branch. When it says no, call `flush` from a background thread before you leave the workspace, and go on after it. Everything else on `App` and `WorkspaceSession` uses the disk and belongs on a background thread.

- Read: `overview`, `document`, `draft_differences`, `texts_without_a_place`, `preview_export`, `root`, and `current` of the settings. While a secret file cannot be read, `preview_export` reads it again and waits for other disk work, so call it from a background thread when it may answer `SecretsUnread`.
- Change: `edit_variable`, `edit_variable_at`, `edit_document`, `open_tab`, `close_tab`, `keep_mine`, and `change` of the settings. Call `flush` (or `write` for the settings) from a background thread afterwards.

| To do | How |
| --- | --- |
| Save | `save(path, &Answers::default(), actor)`. `NeedsAnswer` holds the findings. Ask, then save again with `Answers`. Cancel means do nothing: the draft stays. An MCP client is never asked: what it added is labelled or moved. A finding with `copy_of` holds a copy of a labelled secret, and names the variable that has the value. |
| Settle a conflict | `keep_mine`, then `save`; or `discard_draft` to take the file. |
| Close a tab with a draft | Ask first. Discard is `discard_draft`, keep is `close_tab` alone. |
| Import | `preview_import`, then `import` with the chosen rows. The rows go into the draft. `groups` has one entry per service of a Compose file: ask again with the title the user picks. Show `warnings` and `gone`. |
| Read the file an Environment came from | A source in the YAML is read and watched only after this user confirmed it on this computer. An import by the user confirms its file. Any other source is `SourceState::Unconfirmed`: show the path, ask, then `confirm_source` with the `key` of its `SourceView`. A `#` or `%` in the path is escaped in the key, so two sources never share one. |
| Export | `preview_export` gives the rows and the `left_out` names, `export` writes the file. |
| Show the Git menu | `changes` gives both lists, `diff` one file. See below. |
| Stage, unstage, commit | `stage` and `unstage` take many files, `commit` takes the message. See below. |
| Search history | Pass the text to `history` and `history_counts`. |
| Delete old history | `preview_removal`, ask, then `remove_history`. |
| Close a workspace or quit | `close` writes the drafts and the history that waits. |
| Once an hour | `do_regular_work` writes what waits and prunes history once a day. |

- The `NoticeSink` runs on the thread that made the change. It must not make a call that uses the disk.
- `DraftHasTextWithoutAPlace` tells that the draft file was changed by hand and a text from its secret file fits nowhere. `texts_without_a_place` gives the text. It stays with the draft, also after a save, until `discard_draft`.
- `DraftOfAnotherWindowKept` tells once per copy that another window or process had its own draft of the document. `file` is the path of the copy in the workspace.
- A text or a variable name that looks secret is empty, or `hidden_name_<n>`, in the draft file. `draft_secrets.rs` puts it back from the draft's `*.secret`. A name in `typed_over_scripts` that looks secret is only in that file. The slot of a text also names what the guess used, such as the header beside it, so a draft of another branch is judged as it was typed: read it with `hint_of`.
- `DocumentView::place` names the branch, the document and the file a view was read from. Keep it with an open field and end the edit with `edit_variable_at`: after a branch switch the edit goes to the draft of the branch it was typed on, and `Landed` tells which it was. The drafts of a branch that was left stay in memory for this. Once they are written, the file on disk counts.
- A draft belongs to the name of its branch. After `git branch -m` it stays under the old name: `drafts_by_branch` still counts it there, and a branch with the old name brings it back.
- Renaming an Environment changes its name and not its file, so every branch still finds its `*.secret`.
- A new Environment, made or copied, never takes a file name whose `*.secret` or `*.local` is there already: they belong to another branch. It gets the next free number.
- A value that a script set for a labelled variable is a secret too: the row is `RowValue::Secret` with `is_from_script`, and `reveal_secret` gives that value.
- A label on a variable covers its script value too: the script value stays on screen as a secret, and the value of the file moves to `*.secret`. Without the label both are plain. When a script value covers the value of the file, the user has not seen that one, so the save guard asks before it goes into the YAML. The script value itself stays in `*.local`.
- What the user types or imports wins over a script value, also when it is the value of the file. Then the draft differs only in `typed_over_scripts`, and the save removes the script value. When the `*.local` file cannot be written, the save is done and the user is told, but a draft stays that keeps the script value covered. The next save tries again. A variable that is not in the file and is removed again leaves its script value as it was.
- Redaction, and the guess what looks secret, can take a second on a long text. Take what it needs under the session lock (`page`, `privacy_source`, `finder`), let go, and work after that, or an edit in the UI waits. `e2e/tests/waiting.rs` measures it. Only an edit or a tab can change the state in between: whatever changes the documents, the branch or the finder runs inside `work`, one at a time.
- `*.secret` and `*.local` are shared by every branch. A value that is deleted or unlabelled on one branch stays in them while another local branch has the document. So a row shows a slot only when the document on this branch labels the variable as secret. For the save guard and the redactor every slot counts, except where this branch shows the value in plain text under the same name.
- The values of a `*.secret` file count as labelled secrets, for the save guard and for the redactor, when its document has a merge conflict, a newer format, a kind this version cannot open, or no YAML on this branch. `Listing::without_yaml` names the last ones and `load_private_values` reads the values. The secrets of the drafts of every branch, and of the copies beside them, count too: `list_draft_secrets` reads them when a workspace opens, on a branch switch and on `refresh`.
- While a `*.secret` or `*.local` file beside a document, or the `*.secret` of a draft, cannot be read, its values are unknown. Then `save` and the exports fail with `SessionError::SecretsUnread`, which holds the `StoreError` that names the file; the UI must show that file and not the document, a draft keeps every text in its own `*.secret`, and history shows `***`. `save` and the exports read the file again first, so mending it is enough.
- `SecretSources` (`session/secret_sources.rs`) is the only place that knows which values are secret. It is a copy of what the session holds, taken under the lock: the files, the open, waiting and closed drafts, the labels of each branch, and every `*.secret` and `*.local` value. History, drafts, exports, the save guard and the search of a commit all ask it. Add a new kind of draft or document state there, and to the table in `application/tests/session/known_secrets.rs`.
- A label counts wherever it is, and its script value is looked up by name in the `*.local` that every branch shares, also when the document is broken or not on this branch. For a closed draft the name comes from the slot `variables/<name>` of the draft's `*.secret`, or from `typed/label/<name>` when the variable has no value there. The script value is not copied.
- A label can also be only in the committed YAML of another branch. `.state/labels.yaml` keeps which variable names each branch labels, per document: names only, never a value or its hash. A branch's entry is replaced when the session loads it, and follows each save. A file that only changed on disk can add a name but not remove one, because a checkout writes the files before it moves HEAD. A document that cannot be read keeps its names.
- A branch that was never opened in Pirap on this computer is not known, so a label that only it has hides nothing. The same goes for what falls off the list: it keeps the last 100 branches and 5,000 names (`LabelsOfBranches`), and only the branch put last may be larger. A branch that is gone leaves the list when `branch_panel` reads the branches.
- `change_labels` reads, changes and writes `labels.yaml` under the documents lock, so two windows keep each other's branches. It follows the rule of `state.yaml` for a newer format and for a file that does not parse. In both cases the labels in that file are not known until their branches are loaded again.
- A script that sets a secret needs its own slot name: `variables/…` belongs to labelled variables.
- A later kind of document needs no new check: the save guard reads every text of the YAML. Tell it which fields accept `{{variable}}` in `document_fields.rs`.

### Git menu

The Git menu holds the files of the workspace only: `belongs_to_the_workspace` in `domain/src/changes.rs` is the one rule. A `WorkspacePath` cannot name another file, and starts at the workspace folder, also when the repository starts above it. The ignore lines of a workspace in a subfolder are in the `.gitignore` at the top of the repository, so this menu does not commit them: the branch panel tells the user to.

Every call here blocks: `changes` and `diff` read the disk, `stage` and `unstage` wait for git, and `commit` waits for the hooks, which can take minutes. Call them from a background thread. `StopSwitch::stop` is the only one for the UI thread.

- `Notice::WorktreeChanged` tells that a file or the index changed, here or in another tool. Read `changes` and the open `diff` again then, and also after `BranchesChanged`, for the branch and the last commit. `stage`, `unstage` and `commit` tell it once, so do not read again when they return.
- `changes` answers `None` when there is no repository. A list holds at most `ChangeList::MOST_FILES` files, and `total` counts all. A branch without a commit has no `last_commit`; a branch without an upstream has no `ahead`. `staged_outside` counts what another tool staged outside the workspace: it stays out of the commit and stays staged.
- A file that was edited again after it was staged is in both lists. A new file is `Added`. A renamed file is one row under its new path, and `unstage` of that path also puts the old one back.
- `ChangeKind::MaybeModified` and `FileDiff::NeedsFilter` name a filter, such as `lfs`, that only the git program may run. Reading never runs a program. `FileDiff::CannotConvert` says that git's settings refuse the file: its line ends (`core.safecrlf`) or its `working-tree-encoding`. The file is still listed as modified.
- Private files are not in the unstaged list. One that another tool staged is in the staged list, so that the user can unstage it. Its `diff` is `Private`. A copy that an editor makes, such as `dev.secret~` or `.dev.secret.swp`, is private too: Pirap does not list or commit it. The ignore lines do not name such copies, so `git add -A` in another tool still takes them.
- `stage` and `unstage` do all files or none. `stage` refuses a file with `ChangeKind::Conflicted`.
- `commit(message, None, &stop)` searches what it will commit. It searches the new lines of every file, comments too, and the message (`in_message`). `NeedsAnswer` says where a value looks secret, and which files are too large to search. Ask, then call again with the same message and `Some(&index)`: the answer counts for exactly that content and that message, so others are asked about again. In a binary file and in UTF-16 text only known secrets are looked for, as they are written in UTF-8.
- `FindingPlace::Field` names the field of a document, and its `line` counts inside the text of the field. `FindingPlace::Line` counts in the file. `WorkspacePath::document` gives the `DocPath` to open.
- `changed_by_hook` is there when a hook changed what was committed. It says what a search of the commit found, because nobody was asked; `secrets` is `None` when the commit could not be searched. It is also there, with nothing in `secrets` and `private`, when only the index could not follow the hook. `index_is_behind` tells that git may show this change as staged the wrong way round, until the user unstages it. That happens when the index could not be written, or when a hook such as `git add -A` committed a file that also had other staged content: that content stays in the index.
- `ChangesError::PrivateFiles` names the files. One with `is_in_last_commit` leaves git with `git rm --cached <path>`; any other is taken out with `unstage`.
- The `output` of an error is what the hook or git printed: the end of it when it is long, with known secrets hidden.
- `Busy` means that a stage, unstage, commit, `git init` or switch of this session is running.
- `switch_to` holds a turn of `Turns` (`turns.rs`) on the whole worktree until git is done, hook and all, because git overwrites a file that is saved after it looked. A save, delete, rename, copy, import or export that is pressed meanwhile waits, in this session and in every other session of this app in the same worktree (folders are compared without links), and then answers `BranchMoved` with the draft kept. If git refused the switch, it is done. Drafts, history and labels are private files that git does not touch, so `flush`, `close` and the regular work write them without a turn (`work_on_private_files`), as those of the branch they were typed on: a switch that hangs keeps nobody from quitting. Start an action that depends on the branch with `work_on_this_branch`, not with `work`. When the app quits, the drafts are written first, and then the closed app waits up to 60 seconds for git, because a git that loses its reader in the middle of a switch dies and leaves half of the files.
- `ChangesError::SwitchRefused` says why git refused a switch: files that are not committed, files that git does not keep, an unfinished merge or rebase, or a branch that is open in another worktree. `changes/switch.rs` takes the reason from the state of the repository. Only the paths come from what git printed, which lists them behind a tab in every language.
- `StopSwitch::stop` ends a switch before git starts, or the `post-checkout` hook after it (`HookStoppedAfterSwitch`). Between those it does nothing, because git would leave the files half changed.
- `git init` runs with `GIT_DEFAULT_REF_FORMAT=files`: Pirap cannot read `reftable`, which `init.defaultRefFormat` can ask for.
- `git init`, `stage`, `unstage` and `commit` do not hold the disk work. git writes no file of the worktree in them, and Pirap replaces a file in one step, so git reads the old text or the new one. A hook of a commit can still overwrite a file that is saved while the hook works on it, as with any editor.
- In the UI, `desk/git.rs` makes these calls. It does one write at a time, in the order of the presses, and checks the branch again before a commit. `GitRuns` in `desk/running.rs` knows every write of this run, also of a workspace that is no longer on screen, so that `Desk::finish` can stop them and wait up to 60 seconds for git and its hooks to end.
- `desk/leaving.rs` asks in this order before the window closes: drafts, a running commit, typed commit messages. `leave_after_the_commit` closes the window only when the commit ended as the user expected.
- A test that needs a hook to run while the window goes on uses `WorkInBackground` in `ui/tests/common/mod.rs`. `e2e/tests/git_menu.rs` drives the window against a real repository.
- On a detached HEAD a commit changes the branch key. The drafts, their files, the labels and what else is remembered for the key follow, but only while a commit of this session runs, and only when the new HEAD is built on the one from its start: a hook may commit again or amend, and another tool may have committed in between, which `ChangesError::HeadMoved` tells. When HEAD went elsewhere, the drafts stay with the old commit, as after any checkout. `running_commit` in the state is written before the commit, and names the HEAD from its start and the commit that has the drafts now. Only the end of the commit or the next start clears it, so it also counts when Pirap stopped in between. `Notice::BranchFollowed` tells the new key. An `EditPlace` of the old key still lands. A draft file that cannot be read stays under the old key.
- When a folder gets git (`git init`, or a `.git` that comes from elsewhere), the key changes from `NoGit` to a branch, and the drafts, tabs and labels follow in the same way (`session/following.rs`). A draft that the branch already has stays, and the other one is written from memory to `<name>.yaml.kept-<n>` beside it: `Notice::DraftFromBeforeGitKept` names the file. When `.git` goes away, the drafts of the branch stay in its folder and come back with it.
- Tests use `MemoryChanges`, which is `changes` of `MemoryWorkspace`: `put_committed`, `put_staged` and `put_on_disk` make the files, `fail_next_write` gives the next error, and `start_a_long_hook` holds a write until `end_the_long_hook` or the `StopSwitch`.

## Performance

`./scripts/perf.sh` is gate T18. It measures release builds and fails when a row is over its budget or has no measurement. The result goes to `target/perf/report.json`.

- The budgets are in `scripts/perf-budgets.json`. `judge` names the number that must fit: `median`, `p95` or `worst`.
- To add a row, add its budget, then a function to `ROWS` in `e2e/examples/perf/rows.rs`. Run one row with `target/release/examples/perf make <folder>` and `measure <folder> <row>`.
- The rows of the window come from the app: `pirap --perf <workspace>`, built with a feature named `perf`. It prints one JSON object to stdout, with a list of samples for `window_frame`, `window_first_content`, `window_memory` and `window_idle_cpu`, in the units of the budgets. `PIRAP_DATA_DIR` points at a throwaway folder.

## Check

`./scripts/check.sh` runs everything CI runs. A new dependency of `domain` or `application` also needs a line in `layers.rs`.
