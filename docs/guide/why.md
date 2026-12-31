---
title: Why Pirap
description: Pirap keeps API work as files in your own folder and follows your git branch. Version 0.1.0 covers environments, secrets and history. Requests and tests come later.
faq:
  - q: Is Pirap a replacement for Postman?
    a: Not yet, because version 0.1.0 does not send requests. The plan covers daily request work, including pm scripts, and the import and export of Postman collections. It does not cover Postman's cloud features, such as team package libraries.
  - q: Which operating systems does Pirap run on?
    a: macOS 13.0 or later. Code that only works on macOS is kept in its own layer so that other systems can follow later.
  - q: What does the name mean?
    a: Pirap (พิราบ) is Thai for pigeon, the bird that carries messages.
---

# Why Pirap

Pirap is an API client that stores your work as files in a folder you choose, next to the code those requests call. Nothing in it needs an account or a server.

## What it does today

- **Environments are stored beside the code.** Each one is a YAML file, so a pull request can change the code and its variables together.
- **The screen follows your branch.** Switch branch in any tool and Pirap shows that branch's files. Unsaved edits stay with the [branch where you made them](./git).
- **Secrets stay out of git.** Secret values have [their own files](./secrets). Pirap keeps those files ignored and asks before it saves a credential anywhere else.
- **There is a record of what happened.** [History](./history) says who changed what, when and on which branch.

## What comes next

- **Requests**, one YAML file each, with [`pm` scripts](./scripts), in version `0.2.0`.
- **Import and export** of [OpenAPI, Postman and other formats](./import-export) in version `0.3.0`.
- **Tests** in the same app: [flows](./flows) and [NFTs](./nfts) in version `0.4.0`, and [load tests](./load-tests) in version `0.5.0`.
- **AI access** through a local [MCP](./mcp) server in version `0.6.0`.

## What it is not

- It is not a full git client. It [commits the files of your workspace](./commit) when you press **Commit**, and [switches branch](./git) when you ask. It never forces a switch, amends or pushes.
- It is not a hosted service. To share work, share the folder.
- Version 1.0 does not send gRPC.

## At a glance

| | Version 0.1.0 | Planned |
| --- | --- | --- |
| Where your work is stored | Files in a folder you choose | The same |
| File format | YAML, one file for each environment | YAML, one file for each request |
| Variables | From `.env`, `.envrc`, Cargo, Docker Compose, JSON and YAML | Also from Postman, Insomnia and Bruno |
| Scripts | None | The `pm` commands that common Postman scripts use |
| Load tests | None | Built in, with k6 names, and k6 scripts in and out |
| AI access | None | A local MCP server, off until you turn it on |
| Platform | macOS 13.0 or later | macOS first |

## Inspired by

Pirap is inspired by Postman and Bruno. It is an independent project, not affiliated with or endorsed by either. Postman and Bruno are trademarks of their owners.

## Common questions

<Faq />
