---
title: Status
description: Pirap 0.1.0 opens workspaces, follows git branches, and manages environments, secrets and history. This page lists what each later version brings.
faq:
  - q: Is there a release date for the next version?
    a: No. A phase starts when every test of the phase before it passes, so the phases have an order but no dates.
  - q: Are the screenshots real?
    a: On the pages of released features, yes. They are drawn by the app with sample data, so a few details belong to later versions, such as values from scripts and the number on the MCP menu. Pictures of features that are not built are design drafts, and their captions say so.
  - q: Under which licence is Pirap released?
    a: MIT or Apache-2.0, at your option. The source on GitHub, these docs and the app all use it.
  - q: How do I get the app?
    a: As a DMG file on GitHub Releases. The install page has the steps.
---

# Status

Pirap `0.1.0` is the first version. It opens a workspace folder, follows its git branch, and manages environments, secrets and history. It does not send requests yet. The menus of later versions are in the window and say that they are not available.

| Phase | What it brings | Version | State |
| --- | --- | --- | --- |
| 0 | A trial window with the glass look, a script editor and a flow canvas | None | Done |
| 1 | [Workspace files](./workspace), [git branches and drafts](./git), [commits](./commit), [environments](./environments), [secrets](./secrets), [settings](./settings) and the core of [History](./history) | `0.1.0` | Released |
| 2 | [Requests](./requests) over HTTP and GraphQL, and [`pm` scripts](./scripts) with the vault, packages and the visualizer | `0.2.0` | Next |
| 3 | [Import and export](./import-export), and [SSE, WebSocket and webhooks](./realtime) | `0.3.0` | Planned |
| 4 | [Flows](./flows), with steps in parallel, and [NFTs](./nfts) | `0.4.0` | Planned |
| 5 | [Load tests](./load-tests) and k6 script import | `0.5.0` | Planned |
| 6 | [MCP](./mcp) | `0.6.0` | Planned |

A phase starts only when every test of the phase before it passes. Each version is a [DMG to download](./install). [Versions](./versions) explains the numbers.

## How to read these docs

A page or a section about a feature that is not released says so at its start. It describes the agreed design in the present tense, and details can change while the feature is built.

## Not in version 1.0

- gRPC requests
- Windows and Linux

## Common questions

<Faq />
