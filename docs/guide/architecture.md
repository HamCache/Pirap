---
title: Architecture
description: The planned structure of Pirap. Go packages in a Hexagonal architecture, and a React interface that reaches them only through Wails services.
planned: true
faq:
  - q: What will Pirap be written in?
    a: Go for the rules, files and network, and React with TypeScript for the interface, in a Wails v3 window.
  - q: Will Pirap run the git command?
    a: Yes, the git on your computer, so your hooks, name and signing work as usual. It writes only when you press Initialize Git, switch branch, stage, unstage, commit or discard a change.
---

# Architecture

Pirap is planned as one Go module and a set of TypeScript packages, with a Hexagonal architecture. The rules are in the middle and have no screen, network or disk code.

## Go packages

| Package | Role |
| --- | --- |
| `domain` | Rules and types. No UI, network or file code |
| `application` | Use cases, the check before a save, hiding of secrets, and the ports that adapters implement |
| `store` | Files, git, history and watching for changes |
| `codec` | Import and export formats |
| `net` | HTTP, gRPC, WebSocket, SSE and Kafka, login methods, proxies and TLS |
| `script` | The `pm` script engine, in a process of its own |
| `terminal` | The shells of the Terminal tab |
| `mock` | The mock server |
| `loadgen`, `k6` | The load generator, and runs of k6 scripts with the k6 you installed |
| `mcp`, `agent` | The MCP server, and the link from the AI panel to the provider you chose |
| `pirap` | The program, which wires the others together and holds the Wails services |

## TypeScript packages

| Package | Role |
| --- | --- |
| `ui` | The window and its screens |
| `components` | The building blocks of the screens, such as buttons and menus |
| `icons`, `themes`, `text` | Icons, colours, and the words in English and Thai |

`application` does not depend on any adapter, and only `ui` calls the Wails services. A test will read the code and fail when `domain` uses files, the network or processes, or when a package depends on one it should not.

## One way to save

`application` is the only place that can write a YAML file of a workspace. Each save passes the check for [credentials](./secrets#when-you-save-a-credential) there, so a new screen cannot skip it.

## Pages that Pirap did not write

A script can show a page of its own in the [visualizer](./scripts#visualizer). That page never shares a web view with the app, because a page inside the app's window could reach the Go code. Phase 0 has to prove that the separation holds.

## Three systems

Pirap is planned for macOS, Windows and Linux from the first version. `domain` and `application` are the same on all three. What differs, such as the store for the MCP token, the terminal and the service that starts when you sign in, is in the adapters. Wails draws the interface with WebKit on macOS and Linux and with WebView2 on Windows, so the automated tests run on every system. Tests by hand are on macOS only.

## The window and the service

The app and the MCP service will be one program file that runs as two processes: the window, and a service in the background. Both call the same `application` layer, so [MCP](./mcp) works while the app is closed, with the same permissions.

Every [import](./import-export) converts to one model in the middle, and what the model cannot hold goes into the report. Every export will start from the same model.

## Common questions

<Faq />
