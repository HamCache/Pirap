---
title: Glossary
description: The words Pirap uses, from workspace and draft to flow, NFT and load test, each in one or two sentences.
terms:
  - name: Workspace
    text: The folder you choose. It holds everything Pirap stores for one piece of work, and it can be a git repository or not.
  - name: Collection
    text: A group of requests in a workspace. It can have folders inside it. From version 0.5.0, each flow has a collection of its own.
  - name: Request
    text: One saved API call, with its settings and scripts.
  - name: Vars
    text: The variables of a collection or a folder. A variable of the active environment with the same name is used first.
  - name: Header set
    text: A saved group of headers that every request in the workspace can add.
  - name: Vault
    text: Secrets that only scripts use. They stay on this computer, and Pirap asks before a collection's scripts can reach them.
  - name: Environment
    text: A named set of variables, such as dev or staging. One is active at a time.
  - name: Secret
    text: A variable labelled as secret. Its value stays out of git and does not appear in History.
  - name: Local value
    text: A value that a script set on this computer. It is used before the value in the file and stays out of git until you save it.
  - name: Draft
    text: An edit that is not saved yet, kept on this computer with the git branch where it started.
  - name: Global
    text: Variables of the whole workspace, on their own page in Environment. Every collection can use them, and every other place wins over them.
  - name: Tab
    text: A request, folder or collection left open in the Request menu. Closing a tab does not delete a draft unless you choose to.
  - name: Flow
    text: Steps connected on a canvas and run one at a time along the lines, except inside a Parallel frame, where lanes run together. Planned for version 0.5.0.
  - name: Step
    text: A copy of a request inside a flow, which can be changed without changing the original. Planned for version 0.5.0.
  - name: Source request
    text: The request that a step was copied from. Planned for version 0.5.0.
  - name: Shared value
    text: A value taken from one step's response, a message or a script for later steps. It exists only during that run. Planned for version 0.5.0.
  - name: Previous round
    text: The round of a loop before the current one. A step in the loop can use its values. Planned for version 0.5.0.
  - name: NFT
    text: A non-functional test. It holds pass or fail limits for one or more flows. Planned for version 0.5.0.
  - name: Criterion
    text: One limit of an NFT, such as 95% of responses within 300 ms. Planned for version 0.5.0.
  - name: Load test
    text: Requests sent many times. It is a load plan, which sends one request, or a k6 script. Planned for version 0.6.0.
  - name: VU
    text: A virtual user in a load test. It repeats iterations. Planned for version 0.6.0.
  - name: Executor
    text: The rule that decides how many VUs or iterations a load test runs over time. The names are k6's. Planned for version 0.6.0.
  - name: Iteration
    text: One turn of a VU. In a load plan it sends the request once. In a k6 script it runs the script's function once. Planned for version 0.6.0.
  - name: Threshold
    text: A limit for a whole load test, such as p(95)<300. Planned for version 0.6.0.
  - name: Parallel frame
    text: A box in a flow with up to 10 lanes. The lanes run at the same time. Planned for version 0.5.0.
  - name: History
    text: The append-only record of what happened in a workspace.
  - name: Source file
    text: A file that an environment was imported from, such as .env. Pirap watches it after you agree to read it.
  - name: Credential
    text: A password, key or token. Pirap guesses which values are credentials from their names and format, and asks before it saves one to a YAML file.
  - name: MCP
    text: Model Context Protocol, the way an AI program uses tools in other programs. Planned for version 0.7.0.
  - name: Secret host
    text: A host that you allowed a secret to go to. Pirap asks before the secret goes to another one.
  - name: Mock server
    text: A server on your computer that answers your app with the responses you choose, in place of the real API. Planned for version 0.4.0.
  - name: Route
    text: A method and a path that a mock server answers, such as GET /orders/:id. Planned for version 0.4.0.
  - name: Example
    text: A saved response of a request, with the request that caused it. Planned for version 0.4.0.
  - name: AI panel
    text: The panel at the right of the window where you tell an AI what to do in Pirap. Planned for version 0.8.0.
  - name: Provider
    text: The company or address whose AI the AI panel uses, such as Anthropic. Planned for version 0.8.0.
---

# Glossary

These are the words Pirap uses in the app, the files and these docs. No version is released yet. A word for a feature that comes after version 0.2.0 names its version.

<Terms />
