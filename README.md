<p align="center">
  <img src=".hamcache/design/assets/app-icon/pirap-icon.svg" alt="Pirap logo, a messenger pigeon" width="112" height="112">
</p>

# Pirap

**English** · [ภาษาไทย](README.th.md)

**No account. No cloud. No tracking.**

Pirap (พิราบ, Thai for pigeon) will be an API client for macOS, Windows and Linux. It will store everything as files in a folder you choose and follow your git branch. Windows and Linux will be built and tested automatically, and will rely on the community for reports and fixes.

> [!IMPORTANT]
> Pirap is in planning. There is no app to download yet, and no phase has started. This repository holds the plan, the screen drafts, the design and the documentation site.

## The plan

Pirap will be written in Go with [Wails](https://wails.io/), React and TypeScript, in nine phases:

| Phase | Brings | Version | Status |
| --- | --- | --- | --- |
| 0 | A throwaway test of the window, the editor and the use of memory and disk | none | Not started |
| 1 | Workspace folder, git, environments, secrets and history | 0.1.0 | Not started |
| 2 | HTTP and GraphQL requests, and `pm` scripts | 0.2.0 | Not started |
| 3 | Import and export of OpenAPI, Postman, Insomnia, Bruno, HAR and cURL, and gRPC, SSE, WebSocket and Kafka | 0.3.0 | Not started |
| 7 | A mock server on your computer that answers in place of a real API | 0.4.0 | Not started |
| 4 | Flows on a canvas, and non-functional tests | 0.5.0 | Not started |
| 5 | Load tests with k6 words, and runs of k6 scripts | 0.6.0 | Not started |
| 6 | A local MCP server for AI programs, off until you turn it on | 0.7.0 | Not started |
| 8 | An AI panel in the app, which works with an AI program you already have | 0.8.0 | Not started |

**[pirap.hamcache.work](https://pirap.hamcache.work/)** describes the agreed design of each feature. Phase 7 is built right after phase 3. The plan is in Thai. Download the repository and open [`plan.html`](.hamcache/history/pirap-api-client/plan.html) in a browser, because GitHub shows only its source.

## Sister project

[axum-autodoc](https://axum-autodoc.hamcache.work/) is a published Rust crate that writes an OpenAPI document from plain axum handlers. Pirap is planned to import that document and call the API.

## Sponsor

Pirap will be free and open source. You can help through [GitHub Sponsors](https://github.com/sponsors/jirapat-su).

## Licence

Copyright (c) 2026 Jirapat Sukhonthapong

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option.
