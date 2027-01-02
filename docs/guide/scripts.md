---
title: Scripts
description: Pirap runs pre-request and post-response scripts with the pm commands common Postman scripts use, plus autocomplete, snippets and a sandbox with no file access.
planned: 2
faq:
  - q: Will my Postman scripts run in Pirap?
    a: Scripts that use the supported pm commands are written to give the same results as in Postman. An unsupported command stops with its name and line number.
  - q: Do scripts with pm.vault, pm.visualizer or npm packages work?
    a: Yes. Pirap asks before a script opens the vault, downloads a package or lets a visualizer page load from a host.
  - q: Can a script read files on my computer?
    a: No. Scripts have no file access, and they run with time and memory limits.
  - q: Can I turn scripts off for one request?
    a: Yes. Turn off Run scripts in its Script tab. Then no script runs when you send it, and the scripts of its collection and folders are left out too.
---

# Scripts

Scripts are JavaScript that runs before a request is sent or after its response arrives. They use `pm`, the object that Postman gives its scripts, and Pirap supports the commands that common scripts call.

```js
pm.test("order created", () => {
  pm.expect(pm.response.code).to.equal(201);
});
pm.environment.set("order_id", pm.response.json().id);
```

Write them in the **Script** tab of a request, a folder or a collection. **Pre-request** runs before the request is sent, and **Post-response** runs after the response arrives.

If a pre-request script fails or calls `pm.execution.skipRequest()`, the request is not sent. Test results are in the **Tests** tab of the response. What a script prints with `console.log` is in the [Dev Tools](./requests#dev-tools).

<Shot name="script-tests" alt="The Tests tab of a response: one test passed, and one failed with the message expected 59000 to equal 58000 and the button Go to line 6" caption="A passed and a failed test in the Tests tab, in an earlier prototype with sample data." />

## What is supported

| Command | Use |
| --- | --- |
| `pm.environment`, `pm.collectionVariables`, `pm.globals`, `pm.variables` | Read and set variables |
| `pm.request`, `pm.response` | Read the request and its response. A pre-request script can also change the request |
| `pm.test`, `pm.expect` | Write tests |
| `pm.sendRequest` | Send another request |
| `pm.cookies` | Read cookies. `pm.cookies.jar()` also sets and removes them |
| `pm.execution.skipRequest` | Leave the request unsent |
| `pm.vault` | Read and set secrets in the [vault](#vault) |
| `pm.visualizer` | Show the response as [a page of your own](#visualizer) |
| `pm.require` | Load an [npm or JSR package](#packages) |
| `lodash`, `moment`, `crypto-js`, `ajv`, `chai` | Bundled libraries. `_` is lodash 3, as in Postman, and `require("lodash")` is lodash 4 |
| `tests`, `postman.setEnvironmentVariable` | The older Postman style |

`pm.sendRequest` uses your variables, the saved cookies and the proxy of the request. It does not use the request's Auth tab or client certificate.

You can write `await` outside a function, and use `setTimeout`.

Some parts of Postman are not in Pirap, such as `cheerio`, `tv4`, `xml2Json`, `Backbone`, `Buffer`, `crypto.subtle` and `pm.request.auth`.

`setNextRequest` does nothing when you send one request. It is for [flows](./flows), which are planned for version `0.5.0`.

## Limits

- One script can run for 10 seconds. Time it spends waiting, such as for `pm.sendRequest`, has its own limit of 300 seconds.
- A script can use 256 MB of memory.
- A command that Pirap does not support, such as `pm.execution.runRequest`, stops the script and names the line.

## Vault

The vault holds secrets for scripts on this computer. It is stored in `vault.secret`, which git ignores.

```js
const key = await pm.vault.get("payment-key");
```

`get`, `set` and `unset` return promises, as in Postman, so write `await`. The first time a collection's script opens the vault, Pirap asks whether to allow it. The question names the script, what it wants to do, and the collection with its folder in the workspace. If you allow it, every script in that collection can read, write and delete every value in the vault, and Pirap does not ask again.

If you refuse, the script stops at that line, and Pirap asks again next time. An AI program cannot answer the question.

## Visualizer

`pm.visualizer.set(template, data)` fills a Handlebars template, and the response shows it in a **Visualize** tab. A script in the template reads the data with `pm.getData`.

The page runs in a view of its own, with no access to your files, variables or secrets. It starts with no network. If the template loads a file from a host, Pirap names the host and asks before it allows it. A page can send the data of the response to a host you allow.

- When the template is in the script of a collection or folder, your answer counts for every request in it, and the question says so.
- Pirap asks about at most three hosts in a row. The page then shows without the others, and **Choose again** asks about the next ones.
- **Stop allowing** takes a yes back.
- Pirap asks again when the template changes.
- A page can hold up to 10 MB.

## Packages

```js
const { z } = pm.require("npm:zod@4.1.0");
```

- Packages come from npm or JSR, always with an exact version. Without a version, the script stops and tells you to add one.
- Pirap first asks the registry for the versions and sizes. Then it shows the size and what else the package brings in, and downloads nothing until you agree. All packages together can use up to 50 MB.
- `packages.lock.yaml` in the workspace records each version and its checksum. It is in git, so your team runs the same code. If a download does not match the checksum, Pirap deletes it.
- A package runs in the same sandbox as your script. One that needs files or Node.js modules stops with a message.
- Packages from a Postman team library (`@team/name`) cannot be downloaded. Copy their code into the script instead. From version `0.4.0`, you will paste the code once, and Pirap will keep it in the workspace as a file that your team gets through git.

## Scripts from an import

<Planned :phase="3" />

A script that came from an imported file does not run until you trust it. Read it in the **Script** tab of the request, folder or collection, then press **Trust this script**. The request is sent either way, and the answer says how many scripts did not run.

Pirap remembers the exact text, for this workspace on this computer. If the script changes in any way, it asks again. A teammate who clones the workspace decides for themselves.

## Order

Collection scripts run first, then folder scripts from the outside in, then the request's own script. The order is the same before the request and after the response. The Script tab names the scripts that run.

## Autocomplete and snippets

The editor suggests `pm` commands as you type, and your variables after <code v-pre>{{</code>. **Insert snippet** adds common code to the end of the script, such as a status or response time check. <kbd>⌘</kbd><kbd>F</kbd> finds text in a script.

## Where values go

A value set by a script is saved to a `*.local` file, or to `*.secret` when it is labelled as secret or looks like a credential. Neither is in git. A value set with `pm.variables.set` is gone after the send. See [Environments](./environments#values-from-scripts).

## Common questions

<Faq />
