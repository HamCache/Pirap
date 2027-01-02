<p align="center">
  <img src="docs/public/logo.svg" alt="Pirap logo, a messenger pigeon" width="112" height="112">
</p>

# Pirap

**English** · [ภาษาไทย](README.th.md)

**No account. No cloud. No tracking.**

Pirap (พิราบ, Thai for pigeon) is an API client for macOS, written in Rust. It stores everything as files in a folder you choose and follows your git branch.

> [!NOTE]
> Version 0.2 is the second of nine steps to 1.0.0. It sends HTTP and GraphQL requests, runs `pm` scripts, and manages environments, secrets and history. The [status page](https://pirap.hamcache.work/guide/status) lists every version.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/public/screens/request-dark.webp">
  <img src="docs/public/screens/request-light.webp" alt="The Request screen: a tree of collections, the request Create order with its Params tab, and its response with the status 201 Created, a JSON body and a passed test">
</picture>

*The Request screen, with sample data.*

## What works now

- **Your work stays in a folder.** Each request and environment is a YAML file beside your code. Secret values, history and drafts are in files that git ignores.
- **Send HTTP and GraphQL requests.** Group them in Collections and folders, and choose from twelve kinds of Auth. An example collection is there to try.
- **Test with scripts.** Scripts run before a request and after its response, with the `pm` commands that common Postman scripts use.
- **The screen follows your git branch.** Unsaved edits are kept with the branch where you made them. You can switch branch, stage files and commit in Pirap. It writes to git only when you press the button, and it never pushes or overwrites your changes.
- **Variables come from what you have.** Import `.env`, `.envrc`, Cargo config, Docker Compose, JSON and YAML. Export to `.env`, JSON or a Postman environment.
- **A credential is not saved by accident.** Pirap asks before it writes a value that looks like a password or key to a YAML file.
- **History is a record.** It says who changed or sent what, when and on which branch. Secrets are hidden.
- **English and Thai**, in light and dark.

## What comes later

| Version | Brings |
| --- | --- |
| 0.3.0 | Import and export of OpenAPI, Postman, Insomnia, Bruno, HAR and cURL, and SSE, WebSocket and webhooks |
| 0.4.0 | A mock server on your Mac that answers in place of a real API |
| 0.5.0 | Flows on a canvas, and non-functional tests |
| 0.6.0 | Load tests with k6 words, and runs of k6 scripts |
| 0.7.0 | A local MCP server for AI programs, off until you turn it on |
| 0.8.0 | An AI panel in the app, which works with an AI program you already have |

## Install

1. Download `Pirap-<version>.dmg` from [GitHub Releases](https://github.com/HamCache/Pirap/releases/latest). It runs on Apple silicon and Intel Macs with macOS 13.0 or later.
2. Open it and drag **Pirap** to **Applications**.
3. Open Pirap. macOS says it cannot verify the app, because the app is not notarized by Apple. Close the message.
4. Open **System Settings**, then **Privacy & Security**, and select **Open Anyway**.

[Install](https://pirap.hamcache.work/guide/install) also shows how to check the download.

## Documentation

**[pirap.hamcache.work](https://pirap.hamcache.work/)** describes each feature. To run the site on your computer you need [Bun](https://bun.sh/):

```sh
cd docs
bun install
bun run dev
```

The terminal prints the address to open.

## Development

The app is a Cargo workspace in [`packages/`](packages/README.md). `./tasks/check.sh` runs every check that CI runs, and needs [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) and [Bun](https://bun.sh/). When only documents changed, `./tasks/check.sh docs` is enough.

## Sister project

[axum-autodoc](https://axum-autodoc.hamcache.work/) is a published Rust crate that writes an OpenAPI document from plain axum handlers. Pirap is planned to import that document and call the API from version 0.3.0. See [Use Pirap with axum-autodoc](https://pirap.hamcache.work/guide/axum-autodoc).

## Sponsor

Pirap is free and open source. The first goal is 99 USD a year for the Apple Developer Program, so that macOS opens Pirap without the **Open Anyway** step. You can help through [GitHub Sponsors](https://github.com/sponsors/jirapat-su).

## Licence

Copyright (c) 2026 Jirapat Sukhonthapong

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option.
