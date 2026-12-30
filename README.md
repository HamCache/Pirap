<p align="center">
  <img src="docs/public/logo.svg" alt="Pirap logo, a messenger pigeon" width="112" height="112">
</p>

# Pirap

**English** · [ภาษาไทย](README.th.md)

Pirap (พิราบ, Thai for pigeon) is an API client for macOS, planned in Rust. It sends requests, chains them into flows, checks and load tests them, and stores everything as files in a folder you choose.

> [!NOTE]
> Pirap is in development. The design is agreed, the app is not built, and there is nothing to install yet. Versions will be DMG files on [GitHub Releases](https://github.com/HamCache/Pirap/releases), as [Install](https://pirap.hamcache.work/guide/install) describes. The [status page](https://pirap.hamcache.work/guide/status) lists the phases.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/public/screens/request-dark.webp">
  <img src="docs/public/screens/request-light.webp" alt="Design draft of the Request screen, with a script editor and a 201 Created response">
</picture>

*Design draft of the Request screen.*

## What it is designed to do

- **Keep your work in a folder.** Requests, environments, flows and tests are YAML files. The screen follows your git branch, and secrets stay out of git.
- **Send requests.** HTTP, GraphQL, SSE and WebSocket, with `pm` scripts and autocomplete.
- **Import and export.** OpenAPI, Postman, Insomnia, Bruno, HAR and cURL, with a report of what could not be converted.
- **Test.** Flows on a canvas, non-functional tests, and load tests that use k6 words and scripts.
- **Work with AI programs.** A local MCP server that never returns a value labelled secret, off until you turn it on.
- **Keep a record.** History says who changed what, when and on which branch.

## Documentation

**[pirap.hamcache.work](https://pirap.hamcache.work/)** describes each feature. To run the site on your computer you need [Bun](https://bun.sh/):

```sh
cd docs
bun install
bun run dev
```

The terminal prints the address to open.

## Sister project

[axum-autodoc](https://axum-autodoc.hamcache.work/) is a published Rust crate that writes an OpenAPI document from plain axum handlers. Pirap is designed to import that document and call the API. See [Use Pirap with axum-autodoc](https://pirap.hamcache.work/guide/axum-autodoc).

## Licence

Copyright (c) 2026 Jirapat Sukhonthapong

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option.
