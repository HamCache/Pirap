---
title: Why Pirap
description: Pirap keeps API requests, tests and history as files in your own folder, follows your git branch, and puts flows, checks and load tests in one app.
planned: true
faq:
  - q: Is Pirap a replacement for Postman?
    a: It is designed to cover daily request work, including pm scripts, and to import and export Postman collections and environments. It does not cover Postman's cloud features, such as team package libraries.
  - q: Which operating systems will Pirap run on?
    a: macOS comes first. Code that only works on macOS is kept in its own layer so that other systems can follow later.
  - q: What does the name mean?
    a: Pirap (พิราบ) is Thai for pigeon, the bird that carries messages.
---

# Why Pirap

Pirap is an API client that stores your work as files in a folder you choose, next to the code those requests call. Nothing in it needs an account or a server.

## What it is for

- **Requests are stored beside the code.** One request is one YAML file, so a pull request can change an endpoint and its request together.
- **The screen follows your branch.** Switch branch in any tool and Pirap shows that branch's files. Unsaved edits stay with the branch where you made them.
- **Send, check and load test in one app.** Send a request, chain several into a [flow](./flows), check the flow with an [NFT](./nfts), then [load test](./load-tests) one request.
- **A record of what happened.** [History](./history) says who changed what, when and on which branch.
- **Secrets stay out of git.** Secret values have [their own files](./secrets), and Pirap keeps those files ignored.

## What it is not

- It is not a git client. Pirap reads git and never commits, switches branch or pushes.
- It is not a hosted service. To share work, share the folder.
- Version 1.0 does not send gRPC.

## At a glance

| | Pirap (planned) |
| --- | --- |
| Where your work is stored | Files in a folder you choose |
| File format | YAML, one file for each request |
| Scripts | The `pm` commands that common Postman scripts use |
| Load tests | Built in, with k6 names, and k6 scripts in and out |
| AI access | A local MCP server, off until you turn it on |
| Platform | macOS first |

## Common questions

<Faq />
