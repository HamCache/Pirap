---
title: MCP
description: Pirap's MCP server lets an AI program use the workspaces you allow, even while the app is closed. It is off by default and never returns a value labelled secret.
planned: 6
faq:
  - q: Can other computers reach the MCP server?
    a: No. It listens only on your own computer, and every call needs a token.
  - q: Does the app have to be open?
    a: No. When you turn MCP on, macOS starts a background service each time you sign in.
  - q: Which AI programs can Pirap set up?
    a: Claude Code, Claude Desktop, Codex and VS Code. For others, copy the settings from the MCP screen.
---

# MCP

MCP (Model Context Protocol) is how an AI program uses tools in other programs. Pirap's MCP server lets it read and send requests in the workspaces you allow.

<Shot name="mcp" alt="The MCP screen: an on switch, a port field and install buttons for AI programs" caption="Design draft of the MCP screen." />

## Turn it on

MCP is off until you turn it on in the MCP menu. The server then listens at `http://127.0.0.1:7472/mcp`. You can change the port. The token is stored in the macOS Keychain, or in a file that only your account can read if the Keychain keeps asking for your password.

Then open **Permissions** and allow each workspace that the AI may use. Until you do, it sees none.

One button installs Pirap in Claude Code, Claude Desktop, Codex or VS Code. It backs up the settings file first, leaves other entries alone and does not write the token.

For another program, copy the settings from the same screen. They start `pirap mcp`, a command that connects the program to the service. A program that supports HTTP can use the address and the token instead.

## Tools

You turn permissions on or off for each workspace. A workspace you have not allowed is not visible.

| Tool | At first |
| --- | --- |
| `list_workspaces`, `list_requests`, `get_request`, `get_history` | On |
| `send_request`, `run_flow`, `run_nft` | On |
| `save_request`, `import_file`, `run_load_test`, `delete_item` | Off |

## What an AI cannot do

- Read a value that is labelled secret or looks like a credential. It gets `***`.
- Send a secret to a host you have not used it with. Pirap stops and waits for you.
- Run a script it wrote or edited before you approve it.
- Attach a file from your computer, or remove a secret label.
- Save a value that Pirap recognises as a credential to a YAML file. Pirap [moves it to a secret variable](./secrets#when-an-ai-edits-a-request) or refuses the save, and tells the AI.
- Change its own permissions or approve anything.

When an edit or a send waits for your approval, the MCP icon in the side menu shows how many are waiting. You see the number from every screen. Open **Waiting for you** in the MCP menu to look at each one and decide.

[History](./history) marks what came from MCP.

## Common questions

<Faq />
