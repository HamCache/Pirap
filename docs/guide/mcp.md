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
| **Read:** `list_workspaces`, `list_items`, `get_item`, `search`, `get_format`, `check_item`, `preview_request`, `get_run`, `get_history`, `get_changes`, `get_git`, `get_mock_log`, `export_file` | On |
| **Send:** `send_request`, `send_message`, `load_schema`, `get_token`, `run_flow`, `run_nft`, `stop_run`, `start_mock`, `stop_mock`, `reset_mock` | On |
| **Edit:** `save_item`, `move_item`, `import_file`, `refresh_mock`, `undo_change` | Off |
| **Load test:** `run_load_test`, `control_load_test` | Off |
| **Delete:** `delete_item` | Off |

The tools work while the app is closed. While it is open, you see each step and each changed file as it happens, and you can stop a run.

## What an AI cannot do

- Read a value that is labelled secret or looks like a credential. It gets `***`.
- Send a secret to a host you have not used it with. Pirap stops and waits for you.
- Run a script it wrote or edited before you approve it.
- Attach a file from your computer, or remove a secret label.
- Save a value that Pirap recognises as a credential to a YAML file. Pirap [moves it to a secret variable](#when-an-ai-edits-a-request) or refuses the save, and tells the AI.
- Change its own permissions or approve anything.
- Stage, commit or switch branch. It can read the branch, the changed files and their lines.
- Stop a run that you started, or drop your unsaved edits.

When an edit or a send waits for your approval, the MCP icon in the side menu shows how many are waiting. You see the number from every screen. Open **Waiting for you** in the MCP menu to look at each one and decide.

[History](./history) marks what came from MCP.

## When an AI edits a request

Pirap remembers which host you have sent each secret to. If an AI program changes a request so that a secret would go somewhere new, Pirap stops and asks first, even when you select **Send** yourself. It also asks when an AI sends a secret to a host you have never sent it to, even if nobody changed the request.

<Shot name="secret-host" alt="A question that names the secret api_token, where it comes from and the host collect.example.net, with the buttons Approve and send and Don't send" caption="The question before a secret goes to a new host, with sample data." />

A script that an AI edited does not run until you have read and approved it.

When an AI saves a value that looks like a credential, nobody is there to answer [the warning](./secrets#when-you-save-a-credential). Pirap moves the value to a `*.secret` file and tells the AI the name of the variable. If the value is in a script or in text, where it cannot be moved, Pirap refuses the save and tells the AI the line.

These checks cover changes made through MCP. A program that edits the files directly is outside them.

## Common questions

<Faq />
