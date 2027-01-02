---
title: Why Pirap
description: Pirap keeps API work as files in your own folder and follows your git branch. Version 0.2 sends requests and runs pm scripts. Flows and load tests come later.
faq:
  - q: Is Pirap a replacement for Postman?
    a: For daily request work with pm scripts, it can be. The import and export of Postman collections is planned for version 0.3.0. Pirap does not connect to Postman's cloud, so features that need a Postman account are not in the plan.
  - q: Which operating systems does Pirap run on?
    a: macOS 13.0 or later. Code that only works on macOS is kept in its own layer so that other systems can follow later.
  - q: What does the name mean?
    a: Pirap (พิราบ) is Thai for pigeon, the bird that carries messages.
---

# Why Pirap

Pirap is an API client that stores your work as files in a folder you choose, next to the code those requests call. Nothing in it needs an account or a server.

## What it does today

- **It sends requests.** [Requests](./requests) go over HTTP, with GraphQL and twelve kinds of Auth.
- **Scripts test the response.** [Scripts](./scripts) use the `pm` commands that common Postman scripts use.
- **Requests and environments are stored beside the code.** Each one is a YAML file, so a pull request can change the code and its requests together.
- **The screen follows your branch.** Switch branch in any tool and Pirap shows that branch's files. Unsaved edits stay with the [branch where you made them](./git).
- **Secrets stay out of git.** Secret values have [their own files](./secrets). Pirap keeps those files ignored and asks before it saves a credential anywhere else.
- **There is a record of what happened.** [History](./history) says who changed or sent what, when and on which branch.

## What comes next

- **Import and export** of [OpenAPI, Postman and other formats](./import-export) in version `0.3.0`.
- **[Mock servers](./mock-servers)** that answer in place of a real API in version `0.4.0`.
- **Tests** in the same app: [flows](./flows) and [NFTs](./nfts) in version `0.5.0`, and [load tests](./load-tests) in version `0.6.0`.
- **AI access** through a local [MCP](./mcp) server in version `0.7.0`, and an [AI panel in the app](./ai) in version `0.8.0`.

## What it is not

- It is not a full git client. It [commits the files of your workspace](./commit) when you press **Commit**, and [switches branch](./git) when you ask. It never forces a switch, amends or pushes.
- It is not a hosted service. To share work, share the folder.
- Version 1.0 does not send gRPC.

## At a glance

| | Version 0.2 | Planned |
| --- | --- | --- |
| Where your work is stored | Files in a folder you choose | The same |
| File format | YAML, one file for each request and environment | The same |
| Variables | From `.env`, `.envrc`, Cargo, Docker Compose, JSON and YAML | Also from Postman, Insomnia and Bruno |
| Scripts | The `pm` commands that common Postman scripts use | The same |
| Mock server | None | Built in, on your Mac |
| Load tests | None | Built in, with k6 names. Runs k6 scripts with the k6 you installed |
| AI access | None | A local MCP server, off until you turn it on, and an AI panel |
| Platform | macOS 13.0 or later | macOS first |

## Inspired by

Pirap is inspired by Postman and Bruno. It is an independent project, not affiliated with or endorsed by either. Postman and Bruno are trademarks of their owners.

## Common questions

<Faq />
