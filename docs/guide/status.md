---
title: Status
description: Pirap is in planning and no phase has started. This page lists the phases, what each one brings, and the version it ends in.
faq:
  - q: Is there a release date for the first version?
    a: No. A phase starts when every test of the phase before it passes on macOS, so the phases have an order but no dates.
  - q: Are the screenshots real?
    a: No. Pictures marked as a design draft are drawings, and the others come from an earlier prototype. Real ones replace them as each phase is built.
  - q: Which licence does Pirap have?
    a: MIT or Apache-2.0, at your option. It covers the source, these docs and the app.
  - q: How do I get the app?
    a: You cannot yet. The first version will be on GitHub Releases, for macOS, Windows and Linux.
---

# Status

Pirap is in planning. **No phase has started and there is nothing to download.**

An earlier version in Rust was dropped in January 2027, because it used too much of the computer to build. Pirap starts again from phase 0 in Go, with [Wails](https://wails.io/), React and TypeScript.

| Phase | What it brings | Version | State |
| --- | --- | --- | --- |
| 0 | A throwaway trial of the glass window, the script editor and the flow canvas, on macOS, with a build for Windows and Linux, which also measures memory, disk and build time | None | Not started |
| 1 | [Workspace files](./workspace), [git branches and drafts](./git), [commits](./commit), [environments](./environments), [secrets](./secrets), [settings](./settings) and the core of [History](./history) | `0.1.0` | Not started |
| 2 | [Requests](./requests) over HTTP and GraphQL, and [`pm` scripts](./scripts) with the vault, packages and the visualizer | `0.2.0` | Not started |
| 3 | [Import and export](./import-export), [SSE, WebSocket and webhooks](./realtime), gRPC, Kafka and a terminal tab | `0.3.0` | Not started |
| 7 | [Mock servers](./mock-servers) that answer in place of a real API | `0.4.0` | Not started |
| 4 | [Flows](./flows), with steps in parallel, and [NFTs](./nfts) | `0.5.0` | Not started |
| 5 | [Load tests](./load-tests) and k6 scripts | `0.6.0` | Not started |
| 6 | [MCP](./mcp) | `0.7.0` | Not started |
| 8 | [An AI panel in the app](./ai), which works with an AI program you already have | `0.8.0` | Not started |

Phases are built in the order of this table, so phase 7 comes before phase 4. A phase starts only when every test of the phase before it passes on macOS. Failed tests on Windows and Linux are listed as known problems. [Versions](./versions) explains the numbers.

## How to read these docs

Every page about a feature says at its start that the feature is not released. It describes the agreed design in the present tense, and details can change while the feature is built.

## Systems

Every version will be built for macOS, Windows and Linux. Only macOS will also be tried by hand, because the project has no Windows or Linux computer. Support for those two depends on reports and pull requests from the community. [Install](./install) lists the planned files and the lowest versions.

## Common questions

<Faq />
