---
title: Versions
description: How Pirap versions work. Each build phase ends in a 0.x version, 1.0.0 follows when the file format is stable, and workspace files carry a format number of their own.
faq:
  - q: Which version of Pirap is current?
    a: None. The first one will be 0.1.0. The menu at the top of this site says **Unreleased** until then, and the newest version after that.
  - q: Will a new version of Pirap open my old workspace?
    a: Yes. A newer version reads every older file format.
  - q: What if a teammate has an older version than mine?
    a: The older version does not open files in a newer format. It says which format they need and does not change them.
---

# Versions

Pirap follows [Semantic Versioning](https://semver.org/). Each build phase ends in a `0.x` version, and `1.0.0` follows when the file format is stable and every test in the plan passes on macOS. Each one will be a [download for macOS, Windows and Linux](./install).

## From 0.1 to 1.0

| Version | Phase | Brings |
| --- | --- | --- |
| None | 0 | A trial window, not released |
| `0.1.0` | 1 | Workspaces, git branches, commits, environments, secrets, settings and the core of History |
| `0.2.0` | 2 | Requests and scripts |
| `0.3.0` | 3 | Import, export, SSE, WebSocket, webhooks, gRPC, Kafka and a terminal tab |
| `0.4.0` | 7 | [Mock servers](./mock-servers) |
| `0.5.0` | 4 | Flows and NFTs |
| `0.6.0` | 5 | Load tests and k6 scripts |
| `0.7.0` | 6 | MCP |
| `0.8.0` | 8 | [AI panel](./ai) |
| `1.0.0` | After 8 | All of the above, with a stable file format |

Phase 0 is built and has no version. [Status](./status) says which phase is next.

Fixes between phases raise the last number, such as `0.2.1`.

## What a number promises

| Change | Before 1.0 | From 1.0 |
| --- | --- | --- |
| Fix | `0.2.0` to `0.2.1` | `1.0.0` to `1.0.1` |
| New feature | With the next phase, `0.2.0` to `0.3.0` | `1.0.0` to `1.1.0` |
| Something you rely on breaks | With the next phase, `0.2.0` to `0.3.0` | `1.0.0` to `2.0.0` |

"Something you rely on" means the workspace files and the `pm` commands. The MCP tools and the `pirap` command join them when their phases are released.

## File format

Workspace files carry their own format number, separate from the app's version. It is the first line of each file, `pirap: 1` in the first version, and goes up only when the format changes.

- A newer app reads older formats. It writes the new format only when you save.
- An older app does not open a newer format. It names the format the file needs and leaves the file as it is.

## Changelog

[CHANGELOG.md](https://github.com/HamCache/Pirap/blob/main/CHANGELOG.md) will list the changes in each version.

## Common questions

<Faq />
