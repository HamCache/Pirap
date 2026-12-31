# application

What Pirap can do, as use cases, and the ports that the adapters implement. It depends on `domain` and on no adapter.

## Ports

`Workspaces` opens a folder and gives an `OpenWorkspace` with a `DocumentStore`, `HistoryStore`, `GitReader` and `Watcher`. `AppStore`, `EditorOpener`, `SecretClipboard`, `Clock` and `IdSource` belong to the app. Copy a secret only through `SecretClipboard`: it marks the text for clipboard managers and keeps it on this Mac. `EnvironmentFiles` reads and writes `.env` and the other Environment formats: it takes text, and never runs or opens anything.

- `save` takes the hash that was read. `None` means a new file. When the file changed, the answer is `Conflict` with the hash on disk; pass that hash to overwrite after the user chose. The file is compared again right before the rename, so only an edit between that look and the rename is lost.
- `save` takes changes to secrets, not the whole map. Write `set` before the YAML and `remove` after it, so a crash loses nothing.
- `save` takes a `Cleared<Document>`, which only `SaveGuard::pass` makes. `save_guard::clear` is for tests and exists only with the `testing` feature.
- `save_undoable` saves a document and clears script values in one step: all files change, or none. It refuses a read-only file with `Permission`. `undo` brings every file back byte for byte. When someone else added a value to a private file since, it takes back only what the save changed. When the YAML or the same value changed since, it fails with `Conflict` and writes nothing.
- `save` refuses a read-only YAML file with `Permission` before it writes anything. It writes no YAML when only a secret changed, so that save goes on. `check_writable` gives the same answer: ask it before a save that first writes something else, such as a value moved to the globals.
- `NotPrivate`, in `StoreError` and `HistoryError`, refuses a write of private values to `file` before anything changes. `file` starts at the workspace, so the user can pass it to `git rm --cached` when git tracks it.
- `confirmed_sources` holds the import sources this user agreed to read on this computer, as a hash of `ImportSource::key`. Read or watch no other source.
- `StoreError::Parse` has a line and no text. Errors of `serde-saphyr` print the source, so never log or show them: the file may hold a secret.
- `known_deliveries` holds where each secret has gone from this computer, and `chosen_files` which local files the user chose to send. Both are hashes, made by `Delivery::key` and `FileUse`.
- `Sender` sends one `SendOrder`, in which nothing is left to fill in. It asks the `CookieJar` of the order for each hop.
- `CallbackListener::listen` binds the port of the Callback URL before the browser opens. `wait` gives the parameters that came back, from the query or, for the implicit grant, from the fragment. `Randomness` must be fit for secrets.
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

## Use cases

`App` holds the settings and opens a `WorkspaceSession`. The session owns the documents, drafts, tabs, branch and Environment of one workspace, and tells what changed with a `Notice`.

These calls only touch memory, so the UI thread can make them. `is_at_rest` tells whether every draft is written and no other disk work runs, such as a switch of branch. When it says no, call `flush` from a background thread before you leave the workspace, and go on after it. Everything else on `App` and `WorkspaceSession` uses the disk and belongs on a background thread.

- Read: `overview`, `tree`, `search`, `document`, `variable_card`, `variables_as_text`, `request`, `secret_fields`, `draft_differences`, `texts_without_a_place`, `preview_export`, `root`, and `current` of the settings. While a secret file cannot be read, `preview_export` reads it again and waits for other disk work, so call it from a background thread when it may answer `SecretsUnread`.
- Change: `edit_variable`, `edit_variable_at`, `edit_variables_as_text`, `edit_document`, `edit_document_at`, `set_secret_field`, `set_secret_field_at`, `open_tab`, `close_tab`, `set_folder_open`, `keep_mine`, and `change` of the settings. Call `flush` (or `write` for the settings) from a background thread afterwards.

| To do | How |
| --- | --- |
| Save | `save(path, &Answers::default(), actor)`. `NeedsAnswer` holds the findings. Ask, then save again with `Answers`. Cancel means do nothing: the draft stays. An MCP client is never asked: what it added is labelled or moved. A finding with `copy_of` holds a copy of a labelled secret, and names the variable that has the value. |
| Edit one variable from a card | `variable_card`, then `save_variable` with the `place` of the slot. See below. |
| Edit variables as text | `variables_as_text`, then `edit_variables_as_text` once with the whole text. It changes the draft. |
| Settle a conflict | `keep_mine`, then `save`; or `discard_draft` to take the file. |
| Close a tab with a draft | Ask first. Discard is `discard_draft`, keep is `close_tab` alone. |
| Import | `preview_import`, then `import` with the chosen rows. The rows go into the draft. `groups` has one entry per service of a Compose file: ask again with the title the user picks. Show `warnings` and `gone`. |
| Read the file an Environment came from | A source in the YAML is read and watched only after this user confirmed it on this computer. An import by the user confirms its file. Any other source is `SourceState::Unconfirmed`: show the path, ask, then `confirm_source` with the `key` of its `SourceView`. A `#` or `%` in the path is escaped in the key, so two sources never share one. |
| Export | `preview_export` gives the rows and the `left_out` names, `export` writes the file. |
| Send | `send` with the `SendPorts`. It blocks until the answer is there, so give each tab its own thread and its own `StopSwitch`. See below. |
| Get a token | `get_token` opens the browser when the grant needs it and blocks until the user is done. `token` tells what is kept, `forget_token` removes it. |
| Choose a file to send | `choose_file` remembers it on this computer and gives the text for the request. |
| Show or change cookies | `cookies` and `change_cookies`. |
| Show the Git menu | `changes` gives both lists, `diff` one file. See below. |
| Stage, unstage, commit | `stage` and `unstage` take many files, `commit` takes the message. See below. |
| Change the tree of Collections | `create_collection`, `create_folder`, `create_request`, `rename_in_tree`, `duplicate_in_tree`, `move_in_tree`, `step_in_tree`, `delete_in_tree`. See below. |
| Find a request or an Environment | `search`. With no text, what was opened last comes first. |
| Search history | Pass the text to `history` and `history_counts`. |
| Delete old history | `preview_removal`, ask, then `remove_history`. |
| Close a workspace or quit | `close` writes the drafts and the history that waits. |
| Once an hour | `do_regular_work` writes what waits and prunes history once a day. |

- The `NoticeSink` runs on the thread that made the change. It must not make a call that uses the disk.
- `DraftHasTextWithoutAPlace` tells that the draft file was changed by hand and a text from its secret file fits nowhere. `texts_without_a_place` gives the text. It stays with the draft, also after a save, until `discard_draft`.
- `DraftOfAnotherWindowKept` tells once per copy that another window or process had its own draft of the document. `file` is the path of the copy in the workspace.
- A text or a variable name that looks secret is empty, or `hidden_name_<n>`, in the draft file. `draft_secrets.rs` puts it back from the draft's `*.secret`. A name in `typed_over_scripts` that looks secret is only in that file. The slot of a text also names what the guess used, such as the header beside it, so a draft of another branch is judged as it was typed: read it with `hint_of`.
- `DocumentView::place` names the branch, the document and the file a view was read from. Keep it with an open field and end the edit with `edit_variable_at`, `edit_document_at` or `set_secret_field_at`: after a branch switch the edit goes to the draft of the branch it was typed on, and `Landed` tells which it was. The drafts of a branch that was left stay in memory for this. Once they are written, the file on disk counts.
- A draft belongs to the name of its branch. After `git branch -m` it stays under the old name: `drafts_by_branch` still counts it there, and a branch with the old name brings it back.
- Renaming an Environment changes its name and not its file, so every branch still finds its `*.secret`.
- A new Environment, made or copied, never takes a file name whose `*.secret` or `*.local` is there already: they belong to another branch. It gets the next free number.
- A value that a script set for a labelled variable is a secret too: the row is `RowValue::Secret` with `is_from_script`, and `reveal_secret` gives that value.
- A label on a variable covers its script value too: the script value stays on screen as a secret, and the value of the file moves to `*.secret`. Without the label both are plain. When a script value covers the value of the file, the user has not seen that one, so the save guard asks before it goes into the YAML. The script value itself stays in `*.local`.
- What the user types or imports wins over a script value, also when it is the value of the file. Then the draft differs only in `typed_over_scripts`, and the save removes the script value. When the `*.local` file cannot be written, the save is done and the user is told, but a draft stays that keeps the script value covered. The next save tries again. A variable that is not in the file and is removed again leaves its script value as it was.
- Redaction, and the guess what looks secret, can take a second on a long text. Take what it needs under the session lock (`page`, `privacy_source`, `finder`), let go, and work after that, or an edit in the UI waits. `e2e/tests/waiting.rs` measures it. Only an edit or a tab can change the state in between: whatever changes the documents, the branch or the finder runs inside `work`, one at a time.
- `*.secret` and `*.local` are shared by every branch. A value that is deleted or unlabelled on one branch stays in them while another local branch has the document. So a row shows a slot only when the document on this branch labels the variable as secret. For the save guard and the redactor every slot counts, except where this branch shows the value in plain text under the same name.
- A secret without a value can get a name whose value in `*.secret` belongs to another branch, by a rename. The slot `without_a_value/<name>` in the draft says that this branch did not choose that value. The save does not remove the value, and the draft stays with only that mark, so the variable is still missing here and is not sent. The draft ends when the user types a value, or at the next save after no other local branch has the document. `discard_draft` takes the value of the file.
- The values of a `*.secret` file count as labelled secrets, for the save guard and for the redactor, when its document has a merge conflict, a newer format, a kind this version cannot open, or no YAML on this branch. `Listing::without_yaml` names the last ones and `load_private_values` reads the values. The secrets of the drafts of every branch, and of the copies beside them, count too: `list_draft_secrets` reads them when a workspace opens, on a branch switch and on `refresh`.
- While a `*.secret` or `*.local` file beside a document, or the `*.secret` of a draft, cannot be read, its values are unknown. Then `save` and the exports fail with `SessionError::SecretsUnread`, which holds the `StoreError` that names the file; the UI must show that file and not the document, a draft keeps every text in its own `*.secret`, and history shows `***`. `save` and the exports read the file again first, so mending it is enough.
- `SecretSources` (`session/secret_sources.rs`) is the only place that knows which values are secret. It is a copy of what the session holds, taken under the lock: the files, the open, waiting and closed drafts, the labels of each branch, and every `*.secret` and `*.local` value. History, drafts, exports, the save guard and the search of a commit all ask it. Add a new kind of draft or document state there, and to the table in `application/tests/session/known_secrets.rs`.
- A label counts wherever it is, and its script value is looked up by name in the `*.local` that every branch shares, also when the document is broken or not on this branch. For a closed draft the name comes from the slot `variables/<name>` of the draft's `*.secret`, or from `typed/label/<name>` when the variable has no value there. The script value is not copied.
- A label can also be only in the committed YAML of another branch. `.state/labels.yaml` keeps which variable names each branch labels, per document: names only, never a value or its hash. A branch's entry is replaced when the session loads it, and follows each save. A file that only changed on disk can add a name but not remove one, because a checkout writes the files before it moves HEAD. A document that cannot be read keeps its names.
- A branch that was never opened in Pirap on this computer is not known, so a label that only it has hides nothing. The same goes for what falls off the list: it keeps the last 100 branches and 5,000 names (`LabelsOfBranches`), and only the branch put last may be larger. A branch that is gone leaves the list when `branch_panel` reads the branches.
- `change_labels` reads, changes and writes `labels.yaml` under the documents lock, so two windows keep each other's branches. It follows the rule of `state.yaml` for a newer format and for a file that does not parse. In both cases the labels in that file are not known until their branches are loaded again.
- A script that sets a secret needs its own slot name: `variables/…` belongs to labelled variables.
- A later kind of document needs no new check: the save guard reads every text of the YAML. Tell it which fields accept `{{variable}}` in `document_fields.rs`.

### Send

`send` takes the request, its folders, its Collection, the Environment and the globals as they are on screen, under a short lock. After that it holds no lock until the answer is there, so sends run side by side and the user can go on, also to another branch. `SentAnswer::branch` and the history entry name the branch and the commit the request left from.

- `sending/` builds the `SendOrder` and reads no disk. `SendProblem` says why nothing was sent; only `NotAnswered`, and a login that failed on the way, come after something was sent, and each of those has a history entry, as a stop has.
- `SendProblem::Missing` lists every variable, path variable and secret field without a value at once. A step of the path such as `:id` needs an enabled row with a value. When its row is switched off, it is sent as it is typed.
- A value of a variable may name other variables. A secret value is used as it is.
- Without its own Auth a request takes the one of the nearest folder, then of the Collection. `type: none` stops that search. The secret of an inherited form is in the `*.secret` of the document that has the form.
- A secret typed in a form never stays in the document: `keep_apart` (`secret_fields.rs`) moves it to the edited secrets at each edit and again at the save. The slot `cleared/<slot>` in a draft says that the user emptied a field whose old value is still in `*.secret`.
- `SendOrder::private_headers` names the typed headers whose value holds a secret variable or looks secret. The `Sender` drops them when a redirect leaves the origin. `SendOrder::is_payload_private` says the same about a body with a secret variable or a chosen file: the `Sender` ends the send instead of repeating it to another origin.
- A file is sent only when this user chose it on this computer, for that use: a file chosen as a certificate is not sent as a body. Its real place counts, so a link that now leads elsewhere is refused. The `Sender` gets the real place.
- `Consent` is an argument of `send` and `get_token`, one for each call. Right before a secret, a client certificate or a chosen file leaves for a host, `session/consent.rs` asks it about the deliveries that are new. It blocks the thread of the send, and a stop ends the wait. "No" ends in `SendProblem::NotAgreed` and nothing is sent. A yes is remembered when it is given. An actor who is not the user is never asked: something new is refused. The key has the workspace, the Environment, the document, the variable, field or file, the scheme, host and port, whether TLS is checked, the proxy, and whether auth may go on to other hosts. The secrets of a login are asked about when they go to the login server or to the page in the browser, also when discovery found the address, and a proxy password when it goes to the proxy.
- Variables may fill each other up to 32 levels and 32 MiB. Past that the send ends in `SendProblem::ValuesGrowTooLarge`.
- The values used by a send are hidden in its entry even when they were changed while the answer came. `Authorization`, `Proxy-Authorization`, `Cookie` and `Set-Cookie` are always `***`.
- Cookies are read and written for each hop, not kept in the session, so two windows share them. A cookie value of 8 characters or more, or one that looks secret, counts as a known secret.
- A token and its end are in the slots `oauth2/…` of the document with the Auth form. `oauth2/made_for` is a hash of the login and the Environment: a token made for another one is not used. When a token is over, `send` renews it first, once for all requests that wait for it, unless `refreshes_itself` is off.
- The claims of an ID token are checked (issuer, client, end, nonce). Its signature is not.

### Edit one variable

`variable_card` answers what `{{name}}` is where it is used: the value in use with its level and source, the slot of the Collection (`None` outside a Collection), and the slot of the Environment, or of the globals when no Environment is chosen. The values are those on screen, drafts included. Give it the values of the run when there is one.

- A slot shows what its document says. When a script value covers it, the slot is `Overridden` and `in_use` has the source `LocalFile`; `forget_script_value` clears it. `reveal_written_secret` and `copy_written_secret` give the secret of the slot, `reveal_secret` and `copy_secret` the one in use.
- `save_variable` reads the file again and changes only this variable in it. It writes nothing unless it answers `Saved`. `ChangedElsewhere` tells that the slot no longer has what the card showed: read the card again and keep the typed text. `IsInADraft` tells that a draft changes the same variable. A card of another branch fails with `BranchMoved`.
- `NeedsAnswer` says why it asks. Call again with the `Answer`. A name that is secret in any document, draft or known branch of the workspace is labelled without a question when the slot is empty (`where_the_name_is_secret`).
- An open draft of the document takes over the saved variable and the new hash, so it is not in conflict and a later save of it does not bring the old value back.
- `undo_variable` answers `ChangedElsewhere` when the file changed since, also by a later save in this window. Undo the latest save first. An answer "not a secret" stays remembered.
- An empty text in an empty slot is not saved.
- `edit_variables_as_text` fails with `ChangedMeanwhile` when the variables are no longer those the text was made from. A new name is labelled when the line of a secret is gone in the same edit.

### The tree of Collections

- `tree` gives a flat list in the order on screen. `is_shown` is false inside a closed folder. A request that was never saved is a draft and not in the tree. An item whose file cannot be read has a `problem`.
- A drop, "Move to…" and the ⌥ arrows are one command: a `Place` is the group to go into and the item to stand before. A `Moved` without `undo` changed nothing.
- `rename_in_tree` changes the name in the YAML. The file keeps its name, so tabs, drafts, tokens and other branches need no change.
- Everything of a move is one `DocumentStore::change_many`: all files or none. `undo_move` puts every byte back, and refuses when one of those files or the branch changed since.
- A move or a copy takes along the variables it uses, into the Collection it goes to. A name with another value there gets a number, and the request, its scripts and its draft use the new name. The old Collection keeps its variables. Values come from the files; an unsaved one stays in its draft.
- Show the `MovePreview` before or after: what was carried, which Auth and scripts of the groups around it change, and the names that Pirap could not settle: one that an Environment decides, one that has another value there, and a script that makes a name itself.
- Ask with `preview_tree_deletion` first, then call `delete_in_tree`. It drops the drafts of what it deletes. A copy gets no token of a login, and asks again before a secret goes to a host.
- `search` looks at names and URLs with every known secret hidden, and never at values.

### Git menu

The Git menu holds the files of the workspace only: `belongs_to_the_workspace` in `domain/src/changes.rs` is the one rule. A `WorkspacePath` cannot name another file, and starts at the workspace folder, also when the repository starts above it. The ignore lines of a workspace in a subfolder are in the `.gitignore` at the top of the repository, so this menu does not commit them: the branch window tells the user to.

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
- On a detached HEAD a commit changes the branch key. The drafts, their files, the labels and what else is remembered for the key follow, but only while a commit of this session runs, and only when the new HEAD is built on the one from its start: a hook may commit again or amend, and another tool may have committed in between, which `ChangesError::HeadMoved` tells. When HEAD went elsewhere, the drafts stay with the old commit, as after any checkout. `running_commit` in the state is written before the commit, and names the HEAD from its start and the commit that has the drafts now. Only the end of the commit or the next start clears it, so it also counts when Pirap stopped in between. `Notice::BranchFollowed` tells the new key. An `EditPlace` of the old key still lands. A draft file that cannot be read stays under the old key.
- When a folder gets git (`git init`, or a `.git` that comes from elsewhere), the key changes from `NoGit` to a branch, and the drafts, tabs and labels follow in the same way (`session/following.rs`). A draft that the branch already has stays, and the other one is written from memory to `<name>.yaml.kept-<n>` beside it: `Notice::DraftFromBeforeGitKept` names the file. When `.git` goes away, the drafts of the branch stay in its folder and come back with it.
- Tests use `MemoryChanges`, which is `changes` of `MemoryWorkspace`: `put_committed`, `put_staged` and `put_on_disk` make the files, `fail_next_write` gives the next error, and `start_a_long_hook` holds a write until `end_the_long_hook` or the `StopSwitch`.
