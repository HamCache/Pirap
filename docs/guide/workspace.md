---
title: Workspace files
description: A Pirap workspace is a folder you choose. Everything is stored in its pirap folder as YAML, and secrets, local values, history and drafts stay out of git.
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

The workspace name at the top left switches to another folder.

## Layout

This is what version `0.1.0` writes:

```text
pirap/
  environments/
    dev.yaml
    dev.secret
  history/
  drafts/
  .state/
  .gitignore
```

Each environment is one YAML file, named after the environment. [Edit the YAML file](./environments#edit-the-yaml-file) shows what is in it.

Pirap follows no symbolic links inside `pirap/`. A link there is not read or written.

## In git and out of git

| Path in `pirap/` | In git | What it holds |
| --- | --- | --- |
| `environments/*.yaml` | Yes | Your [environments](./environments) |
| `*.secret` | No | [Secret values](./secrets) |
| `*.local` | No | Values that scripts set on this computer, from version `0.2.0` |
| `history/` | No | [History](./history) of this computer |
| `drafts/` | No | [Unsaved edits](./git#drafts), kept for each branch |
| `.state/` | No | The active environment, the names of the secret variables on each branch, locks and temporary files |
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

## What is stored elsewhere

[Settings](./settings) that belong to the app and not to a workspace are in `~/Library/Application Support/Pirap/`: the theme, the language, the history limits, the list of workspaces and your answers to its questions.

## Files of later versions

Each version adds its own files to the same folder:

| Path in `pirap/` | In git | What it will hold | Version |
| --- | --- | --- | --- |
| `workspace.yaml`, `globals.yaml` | Yes | The order of the sidebar, and variables of the whole workspace | `0.2.0` |
| `collections/` | Yes | [Requests](./requests), one file each | `0.2.0` |
| `packages.lock.yaml` | Yes | Versions of [script packages](./scripts#packages) | `0.2.0` |
| `cookies.secret`, `vault.secret` | No | Cookies and the [script vault](./scripts#vault) | `0.2.0` |
| `flows/` | Yes | [Flows](./flows), one folder each | `0.4.0` |
| `nfts/` | Yes | [NFTs](./nfts) | `0.4.0` |
| `loadtests/` | Yes | [Load tests](./load-tests) | `0.5.0` |

The fields of each file are fixed in the version that adds it.

## Common questions

<Faq />
