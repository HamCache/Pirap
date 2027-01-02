---
title: Workspace files
description: A Pirap workspace is a folder you choose. Everything is stored in its pirap folder as YAML, and secrets, local values, history and drafts stay out of git.
planned: 1
faq:
  - q: Can I edit the YAML files by hand?
    a: Yes. Pirap watches the folder and loads a changed file at once. If you have an unsaved draft of the same item, it keeps the draft and asks which version to keep.
  - q: Can two people use the same workspace?
    a: Yes, by sharing the folder through git or another tool. Secrets, local values, history and drafts stay on each computer.
  - q: What happens if a file was saved by a newer Pirap?
    a: Pirap does not open or change it, and says which file format it needs.
---

# Workspace files

A workspace is a folder you choose. Pirap stores everything for that piece of work in a `pirap/` folder inside it.

## Open a workspace

Choose a folder in the first window, drop one on it, or press <kbd>⌘</kbd><kbd>O</kbd>. Pirap lists the folders you opened before. An empty folder works too, and so does one without git.

Pirap starts with this list, not with the last workspace, and the list keeps 20 folders. The app has one window, so another folder takes the place of the one that is open.

To take a folder off the list, press the × on its row, or press **Select several** to tick more than one and remove them together. **Undo** brings them back until you open a workspace, remove another one or quit. Pirap only forgets the entry. The folder and its files stay on your computer.

The workspace name at the top left switches to another folder.

### Open from a terminal

Give Pirap a folder to open at the start:

```sh
/Applications/Pirap.app/Contents/MacOS/pirap --workspace ~/work/shop
```

That is the line for macOS. On Windows, the program is `pirap.exe` in the folder where you installed it. On Linux, it is `pirap`, or the `.AppImage` file itself.

`--version` prints the version.

## Layout

From version `0.2.0`, a workspace with one collection and one environment looks like this. Version `0.1.0` has no `collections/`, `globals.yaml`, `packages.lock.yaml`, `cookies.secret` or `vault.secret`.

```text
pirap/
  workspace.yaml
  globals.yaml
  packages.lock.yaml
  cookies.secret
  vault.secret
  collections/
    shop/
      collection.yaml
      Create order.yaml
      orders/
        folder.yaml
        List orders.yaml
  environments/
    dev.yaml
    dev.secret
  history/
  drafts/
  .state/
  .gitignore
```

Pirap makes a file when there is something to put in it. Each request and each environment is one YAML file. [Edit the YAML file](./environments#edit-the-yaml-file) shows what is in it.

Pirap follows no symbolic links inside `pirap/`. A link there is not read or written.

A workspace works on macOS, Windows and Linux. If a name cannot be a file name on all three, Pirap gives the file another name and keeps your name inside it. Lines end the same way on every system, so git shows no change when a teammate on another system saves.

## In git and out of git

| Path in `pirap/` | In git | What it holds |
| --- | --- | --- |
| `environments/*.yaml` | Yes | Your [environments](./environments) |
| `collections/**/*.yaml` | Yes | [Collections, folders and requests](./requests), one file each |
| `workspace.yaml` | Yes | The order of the collections, and [header sets](./requests#headers) |
| `globals.yaml` | Yes | Variables of the whole workspace |
| `packages.lock.yaml` | Yes | Versions of [script packages](./scripts#packages) |
| `*.secret` | No | [Secret values](./secrets). `cookies.secret` holds the [cookies](./requests#cookies) and `vault.secret` the [script vault](./scripts#vault) |
| `*.local` | No | Values that [scripts](./scripts#where-values-go) set, and the paths of client certificates |
| `history/` | No | [History](./history) of this computer |
| `drafts/` | No | [Unsaved edits](./git#drafts), kept for each branch |
| `.state/` | No | The active environment, the open tabs and folders, the names of the secret variables on each branch, locks and temporary files |
| `.gitignore` | No | Keeps the private paths out of git on every branch |

Pirap ignores the private files in two places. It adds these lines to your repository's `.gitignore`:

```text
/pirap/**/*.secret
/pirap/**/*.local
/pirap/history/
/pirap/drafts/
/pirap/.state/
```

A second `.gitignore` inside `pirap/` says the same and is not committed, so it still works after you switch to a branch that lacks the first. If git would still take a private file, Pirap [does not write it](./secrets#when-git-tracks-a-private-file).

## When a file cannot be read

If a YAML file has a mistake, for example after a merge, Pirap names the file, and also the line if it can. It does not change the file, and your draft of it is safe. Correct the file in an editor, and Pirap reads it again by itself.

Pirap does not replace a read-only file. It says that it has no permission, and your changes stay in the draft.

## What is stored elsewhere

[Settings](./settings) that belong to the app and not to a workspace are in the [folder of Pirap for your account](./settings#the-settings-file): the theme, the language, the history limits, the list of workspaces, your answers to its questions, and the [script packages](./scripts#packages) you downloaded.

## Files of later versions

Each version adds its own files to the same folder:

| Path in `pirap/` | In git | What it will hold | Version |
| --- | --- | --- | --- |
| `mocks/` | Yes | [Mock servers](./mock-servers), one folder each | `0.4.0` |
| `packages/` | Yes | Code of packages from a Postman team | `0.4.0` |
| `flows/` | Yes | [Flows](./flows), one folder each | `0.5.0` |
| `nfts/` | Yes | [NFTs](./nfts) | `0.5.0` |
| `loadtests/` | Yes | [Load tests](./load-tests) | `0.6.0` |

The fields of each file are fixed in the version that adds it.

## Common questions

<Faq />
