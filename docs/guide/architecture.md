---
title: Architecture
description: Pirap is a Rust workspace with a Hexagonal architecture. The domain holds the rules, and the UI, the files and the formats are adapters around it.
faq:
  - q: What is Pirap written in?
    a: Rust, with gpui-kit for the interface.
  - q: Does Pirap run the git command?
    a: Only when you press Initialize Git, switch branch, stage, unstage or commit, so your hooks, name and signing work as usual. It reads the repository with gix, a git library written in Rust.
---

# Architecture

Pirap is a Rust workspace with a Hexagonal architecture. The rules are in the middle and have no screen, network or disk code.

## Crates

| Crate | Role |
| --- | --- |
| `domain` | Rules and types. No UI, network or file code |
| `application` | Use cases, the check before a save, hiding of secrets, and the ports that adapters implement |
| `ui` | The window and its screens |
| `components` | The building blocks of the screens, such as buttons and menus |
| `icons`, `themes`, `text` | Icons, colours, and the words in English and Thai |
| `store` | Files, git, history and watching for changes |
| `codec` | Import and export formats |
| `net` | HTTP/1.1 and HTTP/2, login methods, proxies and TLS |
| `script` | The `pm` script engine, on QuickJS |
| `webview` | The [page that a script made](./scripts#visualizer), in a locked WebKit view |
| `pirap` | The program, which wires the others together |
| `e2e` | Tests that cross crates |

`application` does not depend on any adapter. A test reads the code and fails when `domain` uses files, the network or processes, or when a crate depends on one it should not.

The [README of the packages](https://github.com/HamCache/Pirap/blob/main/packages/README.md) has the details for contributors.

## One way to save

`application` is the only place that can write a YAML file of a workspace. Each save passes the check for [credentials](./secrets#when-you-save-a-credential) there, so a new screen cannot skip it.

## Crates of later versions

| Crate | Role | Version |
| --- | --- | --- |
| `net` | SSE and WebSocket, added to the crate above | `0.3.0` |
| `mock` | The mock server | `0.4.0` |
| `loadgen` | The load generator | `0.6.0` |
| `k6` | Runs k6 scripts with the k6 you installed | `0.6.0` |
| `mcp` | The MCP server | `0.7.0` |
| `agent` | The link to an AI program, for the AI panel | `0.8.0` |

The app and the MCP service will be one program file that runs as two processes: the window, and a service in the background. Both call the same `application` layer, so [MCP](./mcp) works while the app is closed, with the same permissions.

Every import of an API document will convert to one model in the middle, and every export will start from it. What the model cannot hold goes into the [report](./import-export).

## Common questions

<Faq />
