---
title: Glossary
planned: true
description: The words Pirap uses, from workspace and draft to flow, NFT and load test, each in one or two sentences.
terms:
  - name: Workspace
    text: The folder you choose. It holds everything Pirap stores for one piece of work, and it can be a git repository or not.
  - name: Collection
    text: A group of requests in a workspace. It can have folders inside it. Each flow has a collection of its own.
  - name: Request
    text: One saved API call, with its settings and scripts.
  - name: Environment
    text: A named set of variables, such as dev or staging. One is active at a time.
  - name: Secret
    text: A variable labelled as secret. It can belong to an environment, a collection, a folder, a flow or the whole workspace. Its value stays out of git and does not appear in History.
  - name: Local value
    text: A value that a script set on this computer. It is used before the environment's value and stays out of git until you save it.
  - name: Draft
    text: An edit that is not saved yet, kept with the git branch where it started.
  - name: Tab
    text: An item left open in one menu. Each menu has its own tabs, and closing a tab does not delete a draft unless you choose to.
  - name: Flow
    text: Steps connected on a canvas and run one at a time along the lines, except inside a Parallel frame, where lanes run together.
  - name: Step
    text: A copy of a request inside a flow, which can be changed without changing the original.
  - name: Source request
    text: The request that a step was copied from.
  - name: Shared value
    text: A value taken from one step's response for later steps. It exists only during that run.
  - name: NFT
    text: A non-functional test. It holds pass or fail limits for one or more flows.
  - name: Load test
    text: One request sent many times, following a plan written in k6 words.
  - name: VU
    text: A virtual user in a load test. It sends the request, waits and repeats.
  - name: Executor
    text: The rule that decides how many VUs or iterations a load test runs over time. The names are k6's.
  - name: Parallel frame
    text: A box in a flow with up to 10 lanes. The lanes run at the same time.
  - name: History
    text: The append-only record of what happened in a workspace.
  - name: MCP
    text: Model Context Protocol, the way an AI program uses tools in other programs.
---

# Glossary

These are the words Pirap uses in the app, the files and these docs.

<Terms />
