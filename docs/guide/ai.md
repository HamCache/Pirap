---
title: AI in the app
description: The AI panel lets an AI program you already have write requests, send them and build flows in Pirap. It is off until you choose one. Pirap's tools never show it a secret.
planned: 8
faq:
  - q: Do I have to use AI?
    a: No. Pirap sends nothing to an AI until you choose a provider and agree. Everything else in Pirap works without it.
  - q: Does Pirap store my Claude account?
    a: No. You sign in on Anthropic's own page with Claude Code. Pirap asks Claude Code only whether you are signed in, and never reads your password or token.
  - q: Who pays for the AI?
    a: You use the plan or the credit of your own account with the provider. Pirap adds no charge and shows no prices.
  - q: Which AI programs work?
    a: Claude Code is the one we test. Gemini CLI, Codex and Copilot CLI connect through an open standard, the Agent Client Protocol, and are marked as not tested.
  - q: Can the AI push to git or see my secrets?
    a: Not through Pirap's tools. They cannot stage, commit, switch branch or push, and they show a secret as ***. Claude Code in the panel has no other tools. Another provider has tools of its own, and can read your files and run commands, including git.
---

# AI in the app

The AI panel puts an AI program beside your work. You say what you want, and it uses Pirap to do it: it writes requests, sends them, reads the responses, and builds flows, tests and mocks. You see every step.

<Shot name="ai" alt="The AI panel beside a request: the steps it did, and a card that asks before it sends POST /orders/1043/cancel to localhost:3000" caption="Design draft of the AI panel. It asks before it sends." />

::: warning Claude in the panel is not confirmed yet
Anthropic has rules about how other programs may use Claude Code. We will ask Anthropic before we build this part. If the answer is no, the panel waits, and you use Claude from outside the app through [MCP](./mcp).
:::

## Two ways to use AI

| | AI panel | [MCP](./mcp) |
| --- | --- | --- |
| Where you type | In Pirap | In your AI program, such as Claude Code or Claude Desktop |
| Pirap has to be open | Yes | No |
| What limits it | The level you choose in the panel | The permissions you set for each workspace |
| What the AI can use | Pirap's tools, in the open workspace | Pirap's tools, in the workspaces you allow |

Both follow the same rules for secrets.

## Set it up

1. Select **AI** at the top right, next to the theme button, or press `⌘J`.
2. Choose a **Provider**. Pirap lists the AI programs it finds on your computer.
3. Sign in if you have not done so. For Claude, your browser opens Anthropic's own page.
4. Read what the AI gets to see, then select **Use in this workspace**.

<Shot name="ai-provider" alt="The AI panel with a list of providers: Claude Code is signed in, others are marked as not tested with Pirap yet" caption="Design draft of the list of providers." />

If Claude Code is not on your computer, the panel has a button that opens its install page. Pirap does not install it for you.

## Ask for something

Type in the box at the bottom. The label above it names the request or page you have open, so "explain this response" works. Select the cross on the label to leave it out. Use **Attach a file** to give the AI a file from your computer. Claude Code in the panel cannot open files by itself.

You could ask:

- Explain the response I am looking at.
- Write tests for this request.
- Turn the orders folder into a flow.
- Make a mock from my OpenAPI file.

Each step appears in the panel with the name of what it touched and the result. Select **Stop** to end it. At the end you see what changed, with buttons to look at the difference and to undo.

Edits you have not saved stay yours. The AI does not overwrite them.

## When it asks you

You choose how much the AI may do by itself.

| Level | What happens |
| --- | --- |
| **Look only** | It reads and changes nothing |
| **Ask first** | It reads freely. It asks before it sends, edits, runs or deletes. This is the level at the start |
| **On its own** | It does what the permissions in the [MCP](./mcp) menu allow, and asks for the rest |

**Ask first** and **On its own** both ask before each delete and each load test.

In the panel, when you approve a question, the AI does that one action even if its permission in the MCP menu is off. The permission stays off.

Pirap writes the question from what it is about to do, not from what the AI says about it. You see the real method, host and environment. With **Do not ask again** you allow the same kind of action until the conversation ends, such as `POST` to `localhost:3000` in `dev`.

Some answers can come only from you, outside the panel: a [secret that would go to a new host](./secrets#secrets-in-requests), and a script that the AI wrote or changed.

## What leaves your computer

Your messages, and the requests and responses that the AI opens, go to the company behind the AI you chose. Your AI program sends them, not Pirap. The panel says so before the first use.

A secret shows as `***` to the AI. So does a value that looks like a credential.

Pirap does not save the conversation, and the window has one at a time. It is gone when you start a new one, open another workspace or close Pirap. What the AI did in your workspace is in [History](./history).

## What the AI cannot do through Pirap

- See a secret, a cookie or a certificate file.
- Allow a host, a script or a package, or change its own permissions.
- Stage, commit, switch branch, or throw away your changes.
- Use the terminal or Dev Tools, delete History or change the settings of the app.
- Work in another workspace than the one that is open.

Text in a response or an imported file can try to give the AI instructions. Pirap marks such text as data, but does not rely on the mark. With Claude Code, the questions, the permissions and the rules for secrets hold whatever the AI was told. Another provider can get around them with its own tools.

### Claude Code and other providers

With Claude Code, Pirap turns off its own tools. It has no terminal and cannot open files on your computer. If it reports a tool that is not Pirap's, Pirap closes it.

Pirap cannot turn off the tools of other providers. They may read, change or delete files and run commands on your computer by themselves, and that includes your secret files and the files where Pirap remembers what you approved. Pirap says this before you connect one and asks you to agree.

## If it stops

- **Your limit is used up.** The panel shows when you can go on, if the provider says so. What was done is saved.
- **The AI program closed by itself.** Select **Start again**. Pirap tells it what happened so far.

## Common questions

<Faq />
