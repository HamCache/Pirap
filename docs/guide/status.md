---
title: Status
description: Pirap is designed but not built. This page lists the seven build phases, what each one brings, and what version 1.0 leaves out.
faq:
  - q: Is there a release date?
    a: No. A phase starts when every test of the phase before it passes, so the phases have an order but no dates.
  - q: Are the screenshots real?
    a: Not yet. They are design drafts of the agreed screens, and the numbers in them are examples. Screenshots of the app replace them as each phase is built.
  - q: Under which licence is Pirap released?
    a: MIT or Apache-2.0, at your option. The source on GitHub, these docs and the future app all use it.
  - q: How will I get the app?
    a: As a DMG file on GitHub Releases, starting with version 0.1.0.
---

# Status

Pirap is designed but not built, so there is nothing to download yet. The plan has seven phases, and none has started.

| Phase | What it brings | Version | State |
| --- | --- | --- | --- |
| 0 | A trial window with the glass look, a script editor and a flow canvas | None | Not&nbsp;started |
| 1 | [Workspace files](./workspace), [git branches and drafts](./git), [environments](./environments), [secrets](./secrets) and the core of [History](./history) | `0.1.0` | Not&nbsp;started |
| 2 | [Requests](./requests) over HTTP and GraphQL, and [`pm` scripts](./scripts) with the vault, packages and the visualizer | `0.2.0` | Not&nbsp;started |
| 3 | [Import and export](./import-export), and [SSE, WebSocket and webhooks](./realtime) | `0.3.0` | Not&nbsp;started |
| 4 | [Flows](./flows), with steps in parallel, and [NFTs](./nfts) | `0.4.0` | Not&nbsp;started |
| 5 | [Load tests](./load-tests) and k6 script import | `0.5.0` | Not&nbsp;started |
| 6 | [MCP](./mcp) | `0.6.0` | Not&nbsp;started |

A phase starts only when every test of the phase before it passes. Each version will be a [DMG to download](./install). [Versions](./versions) explains the numbers.

## How to read these docs

These pages describe the agreed design in the present tense. A page whose feature is not built says so at the top. Details can change while a phase is built.

## Not in version 1.0

- gRPC requests
- Windows and Linux

## Common questions

<Faq />
