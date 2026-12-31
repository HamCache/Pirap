---
title: Scripts
description: Pirap runs pre-request and post-response scripts with the pm commands common Postman scripts use, plus autocomplete, snippets and a sandbox with no file access.
planned: 2
faq:
  - q: Will my Postman scripts run in Pirap?
    a: Scripts that use the supported pm commands are designed to give the same results as in Postman. Phase 2 is done only when that is checked against Newman, the Postman command line tool. Newman has no vault, so the vault and packages are checked against the examples in Postman's documentation. An unsupported command stops with its name and line number.
  - q: Do scripts with pm.vault, pm.visualizer or npm packages work?
    a: They are planned for version 1.0. Pirap asks before a script opens the vault, downloads a package or lets a visualizer page use the network.
  - q: Can a script read files on my computer?
    a: No. Scripts have no file access, and they run with time and memory limits.
  - q: Do imported scripts run at once?
    a: No. A script from an imported file does not run until you trust it. If the script changes, Pirap asks again.
---

# Scripts

Scripts are JavaScript that runs before a request is sent or after its response arrives. They use `pm`, the object that Postman gives its scripts, and Pirap supports the commands that common scripts call.

```js
pm.test("order created", () => {
  pm.expect(pm.response.code).to.equal(201);
});
pm.environment.set("order_id", pm.response.json().id);
```

## What is supported

| Command | Use |
| --- | --- |
| `pm.environment`, `pm.collectionVariables`, `pm.globals`, `pm.variables` | Read and set variables |
| `pm.request`, `pm.response` | Read the request and its response |
| `pm.test`, `pm.expect` | Write tests |
| `pm.sendRequest` | Send another request |
| `pm.cookies` | Read cookies |
| `pm.vault` | Read and set secrets in the [vault](#vault) |
| `pm.visualizer` | Show the response as [a page of your own](#visualizer) |
| `pm.require` | Load an [npm or JSR package](#packages) |
| `setNextRequest` | In a [flow](./flows), jump to a later step or end the run |
| `lodash`, `moment`, `crypto-js` | Bundled libraries |

`setNextRequest` cannot go back to an earlier step or leave a frame. It does nothing when you send one request.

## Vault

The vault holds secrets for scripts on this computer. It is stored in `vault.secret`, which git ignores.

```js
const key = await pm.vault.get("payment-key");
```

`get`, `set` and `unset` return promises, as in Postman, so write `await`. The first time a collection's script opens the vault, Pirap asks whether to allow it. If you refuse, the script stops at that line. An AI program cannot answer the question.

## Visualizer

`pm.visualizer.set(template, data)` fills a Handlebars template, and the response shows it in a **Visualize** tab. A script in the template reads the data with `pm.getData`.

The page runs in a view of its own, with no access to your files, variables or secrets. It starts with no network. If the template loads a library from a URL, Pirap lists the hosts and asks before it allows them.

## Packages

```js
const { z } = pm.require("npm:zod@4.1.0");
```

- Packages come from npm or JSR, always with an exact version. Without a version, the script stops and tells you to add one.
- Pirap asks before the first download and shows the size and what else the package brings in. All packages together can use up to 50 MB.
- `packages.lock.yaml` in the workspace records each version and its checksum. It is in git, so your team runs the same code.
- A package runs in the same sandbox as your script. One that needs files or Node.js modules stops with a message.
- Packages from a Postman team library (`@team/name`) cannot be downloaded. The import report names them.

## Order

Collection scripts run first, then folder scripts, then the request's own script.

## Autocomplete and snippets

The editor suggests `pm` commands and your variables as you type. The snippet list adds common tests, such as a status or response time check. It offers only what the script engine supports.

## Where values go

A value set by a script is saved to a `*.local` file, or to `*.secret` when it looks like a credential. Neither is in git. See [Environments](./environments#values-from-scripts).

## Common questions

<Faq />
