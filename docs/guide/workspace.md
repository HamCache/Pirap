---
title: Workspace files
description: A Pirap workspace is a folder you choose. Everything is stored in its pirap folder as YAML, and secrets, local values, history and drafts stay out of git.
planned: 1
faq:
  - q: Can I edit the YAML files by hand?
    a: Yes. Pirap watches the folder and loads a changed file at once. If you have an unsaved draft of the same item, it keeps the draft and asks which version to keep.
  - q: Can two people use the same workspace?
    a: Yes, by sharing the folder through git or another tool. Secrets, local values, history and drafts stay on each computer.
---

# Workspace files

A workspace is a folder you choose. Pirap stores everything for that piece of work in a `pirap/` folder inside it, one file for each request.

## Layout

```text
pirap/
  workspace.yaml
  globals.yaml
  collections/
    orders/create-order.yaml
  environments/
    dev.yaml
    dev.secret
    dev.local
  flows/
    checkout/
      flow.yaml
      layout.yaml
      flow.secret
  nfts/
  loadtests/
  history/
  drafts/
  .state/
  cookies.secret
  vault.secret
  packages.lock.yaml
  .gitignore
```

A flow has its own folder, which also holds its copies of requests. `layout.yaml` stores where each box sits on the canvas, so moving a box does not change what the flow does.

The order of items in the sidebar is saved in `workspace.yaml`, `collection.yaml` and `folder.yaml`. A file that is not in the order goes to the end.

The fields of each YAML file are fixed in the phase that builds it, so these docs do not list them yet.

## In git and out of git

| Path | In git | What it holds |
| --- | --- | --- |
| `workspace.yaml`, `globals.yaml`, `packages.lock.yaml`, `collections/`, `environments/*.yaml`, `flows/`, `nfts/`, `loadtests/` | Yes | Your work |
| `*.secret` | No | [Secret values](./secrets), cookies and the script vault |
| `*.local` | No | Values that [scripts](./scripts) set on this computer |
| `history/` | No | [History](./history) of this computer |
| `drafts/` | No | Unsaved edits, kept for each branch |
| `.state/` | No | Open tabs, open folders, locks and temporary files |
| `.gitignore` | No | Keeps the paths above out of git on every branch |

Pirap ignores these files in two places: your repository's `.gitignore`, and a second `.gitignore` inside `pirap/`. The second one is not committed, so it still works after you switch to a branch that lacks the first.

## What is stored elsewhere

Settings that belong to the app and not to a workspace are in `~/Library/Application Support/Pirap/`: the theme, the language, the list of workspaces and your approvals. The [MCP](./mcp) token is in the macOS Keychain, or in that folder if the Keychain keeps asking for your password.

## Common questions

<Faq />
