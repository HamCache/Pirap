---
title: AI in the app
description: The AI panel lets an AI write requests, send them and build flows in Pirap. You choose the provider and use your own API key. It is off until then. Pirap's tools show a secret as ***.
planned: 8
faq:
  - q: Do I have to use AI?
    a: No. Pirap sends nothing to an AI until you choose a provider and agree. Everything else in Pirap works without it.
  - q: Can I use my Claude or ChatGPT plan?
    a: Not in the panel. It needs an API key, which the provider bills by use. To use a Claude plan, connect Claude Code to Pirap through MCP.
  - q: Where is my API key?
    a: In the password store of your computer, not in the workspace or git. On Linux without one, it is in a file that only your account can read. Pirap sends it only to the provider you saved it for, and does not show it again.
  - q: Who pays for the AI?
    a: You do, to the provider, for what you use. Pirap adds no charge. It shows the number of tokens, not the price.
  - q: Which providers work?
    a: Anthropic is the one we test. OpenAI, Google and other services that work like OpenAI, such as LM Studio on your own computer, are marked as not tested.
  - q: Can the AI push to git or see my secrets?
    a: No. It has only Pirap's tools. They cannot stage, commit, switch branch or push, and they show a secret as ***.
---

# AI in the app

The AI panel puts an AI beside your work. You say what you want, and it uses Pirap to do it: it writes requests, sends them, reads the responses, and builds flows, tests and mocks. You see every step.

<Shot name="ai" alt="The AI panel beside a request: the steps it did, and a card that asks before it sends POST /orders/1043/cancel to localhost:3000" caption="Design draft of the AI panel. It asks before it sends." />

## Two ways to use AI

| | AI panel | [MCP](./mcp) |
| --- | --- | --- |
| Where you type | In Pirap | In your AI program, such as Claude Code or Claude Desktop |
| What you pay with | An API key of your own, billed by use | The account of that program, such as a Claude plan |
| Pirap has to be open | Yes | No |
| What limits it | The level you choose in the panel | The permissions you set for each workspace |
| What the AI can use | Pirap's tools only, in the open workspace | Pirap's tools in the workspaces you allow, and the tools of that program |

Pirap's tools follow the same rules for secrets in both. An AI program outside Pirap that can read your files can still open your `*.secret` files.

## Set it up

1. Select **AI** at the top right, next to the theme button, or press `⌘J`.
2. Choose a **Provider**.
3. Paste your API key. **Get a key** opens the page of the provider where you make one.
4. Select **Check and save**. Pirap asks the provider if the key works, then saves it.
5. Read what the AI gets to see, then select **Use in this workspace**.

<Shot name="ai-provider" alt="The AI panel before the first use: a choice of provider, a box for the API key, and a note that the key stays in the password store of the computer" caption="Design draft of the first step." />

| Provider | State |
| --- | --- |
| Anthropic | Tested with Pirap |
| OpenAI, Google | Not tested yet |
| Another address | Not tested. For a service that works like OpenAI, such as LM Studio on your computer |

For another address you type the address and the name of the model. If you change the address later, you type the key again. The key is optional. An address outside your computer has to use `https` when it gets a key. The model has to be one that can use tools.

### Your API key

Pirap keeps the key in the password store of your computer: Keychain on macOS, Credential Manager on Windows and Secret Service on Linux. A Linux computer without Secret Service gets a file that only your account can read.

The key belongs to the app, not to a workspace, so it never goes into git. After you save it, Pirap shows only the day you saved it. Select the lock at the top of the panel to replace or remove a key. Removing it takes it off this computer only. To stop it everywhere, also delete it on the page of the provider.

### What it costs

The provider bills you for what you use. At the bottom of the panel you choose the model, and you see how many tokens the conversation has used. After every 50 steps the AI stops and asks if it may go on, so that it does not use up your credit by itself.

## Ask for something

Type in the box at the bottom. The label above it names the request or page you have open, so "explain this response" works. Select the cross on the label to leave it out. Use **Attach a file** to give the AI a file from your computer. It cannot open files by itself.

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

Your messages, and the requests and responses that the AI opens, go from Pirap to the provider you chose, such as Anthropic. With another address, they go there. The panel names the place before the first use in a workspace, and again when you change the provider.

In what the AI opens, a secret shows as `***`. So does a value that looks like a credential. What you type in the box goes out as you typed it.

Pirap does not save the conversation, and the window has one at a time. It is gone when you start a new one, open another workspace or close Pirap. What the AI did in your workspace is in [History](./history).

## What the AI cannot do

- See a secret, a cookie or a certificate file.
- Allow a host, a script or a package, or change its own permissions.
- Stage, commit, switch branch, or throw away your changes.
- Use the terminal or Dev Tools, delete History or change the settings of the app.
- Work in another workspace than the one that is open.

Text in a response or an imported file can try to give the AI instructions. Pirap marks such text as data, but does not rely on the mark. The questions, the permissions and the rules for secrets hold whatever the AI was told, with every provider.

## If it stops

- **Your credit is used up, or you sent too much at once.** The panel shows what the provider says, with a button to its billing page and **Try again**. What was done is saved.
- **The key no longer works.** Paste a new one. The conversation stays.
- **The connection was lost.** Select **Try again**. Pirap sends the conversation again and does not repeat the steps that were done.
- **The conversation is very long.** Pirap leaves out the oldest results and says so. The AI can read them again.

## Common questions

<Faq />
