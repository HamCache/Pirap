# domain

The rules of Pirap: types and pure functions, with no screen, network or disk code. `e2e/tests/layers.rs` lists the crates it may use.

## Main types

| Type | What to know |
| --- | --- |
| `DocPath` | A checked path under `pirap/`. Its place decides the `DocKind`. `secret_file()` and `local_file()` name the files beside it, and `from_any_file()` goes back. |
| `Document` | Use `read_file` and `write_file` for YAML: they handle the `pirap: 1` line. The serde derive is for drafts. Unknown fields stay in `extra`. |
| `Variable` | `Plain` or `Secret`. A file that has a value beside `secret: true` does not load. |
| `SecretMap`, `LocalMap` | The contents of `*.secret` and `*.local`. `SecretValue` prints `***`; only `expose()` gives the value. A `ScriptValue` in `LocalMap` says if a script set text or JSON; `text()` is what `{{name}}` gives. |
| `Request` | What a `<request>.yaml` holds. `Auth::read` makes the typed form of an `AuthData`. `address_line` is the URL with the params that are on, and `type_address` puts an edited one back into the URL, the params and the path variables. |
| `Document::secret_fields` | The fields of Auth, the proxy and the client certificate that must not stay in YAML, with the slot each has in `*.secret`. A text that is only `{{name}}` may stay. |
| `tree_order` | The `order` list of a workspace, Collection or folder. A request is listed as `create.yaml`, a folder or Collection by its folder name. Reading never fails: an unknown or repeated name is passed over, and what is not listed comes last by name. |
| `script_names` | The names that a script writes out in `pm.variables` and `pm.collectionVariables`, and whether it makes a name itself. |
| `template::placeholders` | The one place that reads `{{name}}`. |
| `Address` | The scheme, host and port that a URL leads to. It refuses a URL that two clients could read in two ways, such as one with `\` or `%` in the host. |
| `Cookies` | The jar of a workspace, after RFC 6265bis. `take` reads a `Set-Cookie`, `header_for` gives what goes to an `Address`. `psl` holds the domains that many sites share. |
| `Address` | The scheme, host, port and path of a URL. The host is in its ASCII form (`xn--…`), so one place has one name in cookies, questions and saved answers. |
| `PackageId`, `PackageLock` | A package of `pm.require` with its exact version, and what `packages.lock.yaml` holds: the checksum, the size when it is unpacked and the exact version of everything it needs. `VersionRange` reads what npm writes, such as `^1.2.0`; only a package may ask for a range, never a script. |
| `Delivery` | One secret or certificate that goes to one `Destination` with one Environment. `key()` is the hash that the app folder keeps. For a file it is made from the real path (`file`); the path as the request has it (`written`) is only shown. |
| `LookupScope` | Finds a variable: run, Environment, Flow, folders, Collection, global. |
| `variable_text` | Variables as text, one `name: value` per line. A line that starts with `#` is switched off, and a secret is `***`. `read` takes the variables the text was made from, so labels, descriptions and hidden values survive. |
| `BranchKey` | `directory_name()` is the folder under `drafts/`. A very long name becomes a hash, so read the branch from the `Draft` inside. |
| `Actor` | Who did it. `Pirap` is the app itself, for the automatic pruning. |
| `HistoryEntry`, `StoredEntry` | Write the first, read the second. `StoredEntry::redact` is the only way to its text. |
| `KeptBodies`, `StoredBodies` | The bodies of a request in History, beside the event and never in it, so that a list, a search, MCP and an export do not carry them. `cut_to_json_bytes` cuts them after the secrets are hidden, the answer before the request. |
| `secret_guess::guess` | Gives the exact parts of a value that look secret, and why. `guess_in_text` is for text that has no name. `guess_in_file` is for the text of a whole file: it also takes the names in it, such as `password: value`, and leaves a hash or an id alone when its name says so. `guess_in_a_body` gives the parts of both and reads the text once. |
| `env_file` | What an import read, how it differs from an Environment (`import_rows`, `source_changes`), and what an export writes (`export_rows`). |
| `Redactor` | The only maker of `RedactedText`. Give it every secret of the workspace. A secret with `%` in it is also found as `with_params` and `path_value` write it, and as a server reads it (`forms_of_an_encoded_text`). A new way to write a value in a URL belongs in that function. |
| `spellings_in_the_host` | The other ways in which a secret comes back when it fills a part of a host: small letters, `xn--…` and its own script. Add them to the secrets of a send. `spellings_in_another_host` does the same for a host that a server named, as in a redirect. |
| `Lanes` | Places commits in the git graph. Keep it between pages. |
| `MenuOrder` | The user's order of the menus on the left. Reading never fails: it skips a repeated or unknown name and puts a missing menu in its first place. |
| `FormatVersion` | Check `is_readable()` before you read the rest of a file. |
