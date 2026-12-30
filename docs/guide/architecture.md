---
title: Architecture
description: Pirap is planned as a Rust workspace with a Hexagonal architecture. The domain holds the rules, and the UI, network, files and MCP are adapters around it.
planned: true
faq:
  - q: What is Pirap written in?
    a: It is planned in Rust, with gpui-kit for the interface.
  - q: Why does the MCP server follow the same rules as the app?
    a: Both call the same application layer, which holds the permissions and hides secret values.
---

# Architecture

Pirap is planned as a Rust workspace with a Hexagonal architecture. The rules are in the middle and have no screen, network or disk code.

## Crates

| Crate | Role |
| --- | --- |
| `domain` | Rules and types. No UI, network or file code |
| `application` | Use cases, permissions and hiding of secrets |
| `ui` | The desktop interface |
| `mcp` | The MCP server |
| `store` | Files, git reading and history |
| `net` | HTTP, GraphQL, SSE and WebSocket |
| `script` | The `pm` script engine, on QuickJS |
| `codec` | Import and export formats |
| `loadgen` | The load generator |

`application` does not depend on any adapter. A test will read the code and fail when `domain` uses files, the network or processes.

## Why two programs

The app and the MCP service are separate programs that call the same `application` layer. That is how MCP works while the app is closed, with the same permissions.

## Formats

Every import converts to one model in the middle, and every export starts from it. What the model cannot hold goes into the report.

## Common questions

<Faq />
