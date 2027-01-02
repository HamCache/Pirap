# Changelog

All notable changes to Pirap are documented here.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
[Versions](https://pirap.hamcache.work/guide/versions) says what a version number promises.

## [Unreleased]

## [0.2.1] - 2027-01-02

### Fixed

- A `post-commit` hook in the hooks folder can stage files or commit again at once after a commit from Pirap. On a slow computer, its commit could be lost. This needs git 2.54 or later.

## [0.2.0] - 2027-01-02

### Added

- The Request menu, which opens first in a workspace. It lists your drafts and Collections, opens requests in tabs, starts a new request with ⌘T, and keeps the open tabs of each branch for the next start.
- Each request, folder and Collection is a YAML file in `pirap/collections/`. Unsaved edits stay in a draft: you can see what changed, go back to the saved request, and choose which version stays when the file changes outside Pirap.
- An example collection to try, with ten requests to JSONPlaceholder and tests for each. Make it from the New menu, or from the button in the sidebar while the workspace has no collection. Nothing is sent until you send a request.
- Send a request with the Send button or ⌘↩. The button becomes Stop until the response comes, and ⌘. stops it too. Each tab sends and stops by itself, and closing a tab stops its request.
- When a request cannot be sent or gets no response, Pirap says why and shows where to correct it.
- A question before a secret goes to a host for the first time, also when a script could send it. Pirap asks too before saved cookies go through the proxy of a request or to a server whose certificate is not checked.
- A bar at the bottom of the window with the branch, a button that opens Pirap on GitHub in your browser, and the version. Select the version to open Settings.
- Your own order of the menus on the left: drag a menu, press ⌥↑ or ⌥↓, or right-click it. ⌘1 to ⌘8 and the View menu follow your order, and Pirap keeps it on this Mac for every workspace.
- The Request tab of History: each request that was sent, with its status, time, size and tests, and why one was stopped or not sent. Secrets are hidden.
- "View full request and response" in the Request tab of History opens the bodies and headers of a send in a window, with search and copy. A body over 1 MB is cut, and secrets show as `***`.
- "Open in new tab" in the Request tab of History opens an old request as an unsaved one. Nothing is sent until you press Send, its secrets are empty, and Save starts at the folder the old request is in.
- ⌘S saves the request, Collection, folder or environment on the screen, from any field, as its Save button does. What you are still typing is saved with it.
- Search your requests and environments with ⌘K or the search box of the top bar. It lists what you opened last before you type, marks what matches, and never searches or shows a secret value.
- A menu for each item of the Collections tree: create, rename, move and delete requests and folders, duplicate requests, and create, rename, duplicate and delete Collections. Drag an item, or press ⌥↑ or ⌥↓, to change the order, and undo each move.
- Move a request or folder to another Collection, or duplicate a request to one. The variables it uses go along, and Pirap asks first when something changes.
- Twelve kinds of Auth, from Bearer Token and OAuth 2.0 to AWS Signature and Akamai EdgeGrid. A request can also inherit the one of its folder or Collection. Passwords and tokens stay in `*.secret` files.
- Get new token for OAuth 2.0 and OpenID Connect, with a sign-in in your browser when the login needs one. Pirap can refresh the token for you.
- Params with path variables, and bulk edit of a table as text. Headers show what Pirap adds by itself, and a header set keeps headers for every request in the workspace.
- Every kind of body: form-data with files, x-www-form-urlencoded, raw, binary and GraphQL. GraphQL loads the schema of the server and suggests its fields.
- Settings of a request: HTTP version, timeout, redirects, cookies, proxy, client certificate and TLS.
- The response with its body, headers, cookies and tests. The body can be shown as raw text, formatted or as a preview, searched, copied and saved to a file.
- A card on every `{{variable}}`. Point at it, or press ⌥↩, to see its value and where it comes from, and to change it there.
- Variables of a folder, a Collection and the whole workspace, beside those of the environment. Names such as `{{$guid}}`, `{{$timestamp}}` and `{{$randomInt}}` get a new value.
- Scripts before a request and after its response, with the `pm` commands that common Postman scripts use, tests and snippets. They run without access to your files. What a script saves stays on this Mac until you save it to the environment.
- Suggestions while you type: `pm` commands in scripts, and the names of your variables in scripts, raw bodies and GraphQL.
- `pm.vault` keeps secrets for scripts on this Mac. Pirap asks before the scripts of a Collection use it.
- `pm.require` loads packages from npm and JSR by exact version. Pirap asks before it downloads one, and `packages.lock.yaml` records its checksum.
- `pm.visualizer` shows a response as a page of your own in the Visualize tab. Pirap asks before the page reaches a host.
- Docs of a request, a folder and a Collection, in Markdown with a toolbar and a preview.
- A page for each Collection and folder, with the headers, variables, auth, scripts, starting values and proxy of the requests inside. A Collection also has client certificates and a list of its secrets. Its variables can be edited as text.
- A Cookies window that lists the cookies of the workspace by domain, where you add, change and delete them.
- Dev Tools, with ⌥⌘I or the button at the bottom. Console shows what scripts print, Network shows each request with its times, and Performance shows the CPU and memory Pirap uses.
- A warning before a credential in a request, a folder or a Collection is saved to YAML. One button moves the values to secret variables, and Pirap shows the places you have to correct yourself.

### Changed

- ⌘W closes the open tab of the Request menu. Without one it closes the window as before, and ⇧⌘W always closes the window.
- The branch button moved from the top bar to the bar at the bottom. It opens the branches in a window, which closes when a switch succeeds, when you press its close button or when you open the Git menu from it, and stays open with the reason when git refuses.
- The smallest window is 900 × 624, so that every menu stays clear of the bar at the bottom. A smaller window from an older version opens at that size.

### Fixed

- Save no longer replaces a YAML file that is read-only. It says that it has no permission, and your changes stay in the draft.
- A secret without a value that you rename to the name of a deleted secret no longer takes the value that another branch keeps under that name. It stays without a value, and the change stays in the draft, until you type one.
- A menu of a variable or an environment closes when a question opens over it.
- A variable that you add or rename is labelled as secret when another environment has a secret with that name. Before, it was saved in plain text when the value did not look like a credential. When such a name already has a plain value, Pirap asks before it saves.

## [0.1.1] - 2026-12-31

### Fixed

- The list of recent folders counts the day again when you come back to the window, shows the branches after a broken settings file is repaired, says Today for a folder you left while it was opening, and shows no branch for a folder that is gone.

## [0.1.0] - 2026-12-31

The first version. It manages environments, secrets and history in a folder you choose. It does not send requests yet.

### Added

- Workspaces: open any folder, with or without git. Pirap stores its work as files in a `pirap/` folder there, and lists the folders you opened before.
- Git branches: the screen follows the branch, also when you switch in another tool. A panel shows the branches, their drafts and the git graph, switches to another branch and opens the folder in VS Code. If git refuses to switch, the panel says why. Pirap never forces a switch, so your changes are not overwritten.
- Initialize Git: a button that runs `git init` in a workspace without a repository. It commits nothing.
- Commits: the Git menu lists the changed files of the workspace as a list or a tree, shows their lines, and stages, unstages and commits them. Your hooks run as usual. Pirap asks before it commits a value that looks like a credential, and never commits a private file. It never pushes, amends or skips a hook.
- Drafts: unsaved edits are kept on disk for each branch. If the file changes somewhere else, you choose which version stays.
- Environments: create, rename, duplicate and delete them, and choose the active one. Add, edit, rename, turn off and delete their variables.
- Import of variables from `.env`, `.envrc`, `.cargo/config.toml`, Docker Compose, JSON and YAML, without running any command in the file. When the source file changes, you choose which values to take.
- Export of an environment to `.env`, JSON or a Postman environment. Secrets are left out unless you include them.
- Secrets: values labelled secret are stored in `*.secret` files that git ignores. Pirap asks before it saves a value that looks like a credential to a YAML file, refuses to write a secret to a file that git tracks, and names the private files that git could take.
- History: who changed what, when and on which branch, without secret values. It keeps 90 days or 500 MB, and you can change both.
- Settings for the language, the theme, the sidebar width and the history limits.
- A button in the top bar, and ⌘B, that hide the sidebar and leave more room for the page.
- English and Thai, in a light and a dark theme. The app starts light, and the settings can make it dark or follow macOS.
- One DMG for Apple silicon and Intel Macs with macOS 13.0 or later. The app is not notarized by Apple, so the first start needs [Open Anyway](https://pirap.hamcache.work/guide/install).
- The documentation site at [pirap.hamcache.work](https://pirap.hamcache.work/).
- The licence: MIT or Apache-2.0, at your option.

[Unreleased]: https://github.com/HamCache/Pirap/compare/v0.2.1...HEAD
[0.2.1]: https://github.com/HamCache/Pirap/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/HamCache/Pirap/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/HamCache/Pirap/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/HamCache/Pirap/releases/tag/v0.1.0
