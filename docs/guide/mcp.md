---
title: MCP
description: Pirap's MCP server lets an AI program use the workspaces you allow, even while the app is closed. It is off by default and never returns a value labelled secret.
planned: 6
faq:
  - q: Can other computers reach the MCP server?
    a: No. It listens only on your own computer, and every call needs a token.
  - q: Does the app have to be open?
    a: No. When you turn MCP on, your system starts a background service each time you sign in.
  - q: Which AI programs can Pirap set up?
    a: Claude Code, Claude Desktop, Codex and VS Code. For others, copy the settings from the MCP screen.
---

# MCP

MCP (Model Context Protocol) is how an AI program uses tools in other programs. Pirap's MCP server lets it read and send requests in the workspaces you allow.

<Shot name="mcp" alt="The MCP screen: an on switch, a port field and install buttons for AI programs" caption="Design draft of the MCP screen." />

## Turn it on

MCP is off until you turn it on in the MCP menu, or until you install Pirap in an AI program there. The server then listens at `http://127.0.0.1:7472/mcp`. You can change the port. The token is stored in the macOS Keychain, the Windows Credential Manager or the Secret Service of Linux. When that does not work, it is in a file that only your account can read.

Then open **Permissions** and allow each workspace that the AI may use. Until you do, it sees none.

One button installs Pirap in Claude Code, Claude Desktop, Codex or VS Code. It backs up the settings file first, leaves other entries alone and does not write the token. If Pirap cannot read the settings file, it changes nothing. **Remove** takes out only Pirap's entry. Quit Claude Desktop and open it again after you install or remove Pirap there.

Each program you install gets a token of its own. That is how Pirap knows which program did what, and removing a program ends its access at once. **Regenerate** replaces the token that you copy for other programs, and the old one stops working at once. Pirap asks before it does this.

For another program, copy the settings from the same screen. They start `pirap mcp`, a command that connects the program to the service. A program that supports HTTP can use the address and the token instead.

## Tools

What the AI reads, such as requests and responses, goes to the company behind your AI program. Secrets show as `***`.

You turn permissions on or off for each workspace. A workspace you have not allowed is not visible. If you turn a permission or MCP off, or stop allowing a workspace, the running work that depends on it stops at once.

<Shot name="mcp-permissions" alt="The Permissions screen: one column for each workspace, with switches for reading, sending, editing, load tests and deleting" caption="Design draft of the Permissions screen." />

### Read

These are on at first.

| Tool | What it does |
| --- | --- |
| `list_workspaces` | Lists the workspaces you allowed |
| `list_items`, `get_item` | Lists and reads requests, environments, flows, mock servers and the rest |
| `search` | Searches all menus at once |
| `get_format`, `check_item` | Says how a file is written, and checks an item without writing it |
| `preview_request` | Shows the request as it would be sent, after the variables are filled in |
| `get_run` | Reads the result of something that runs or has ended |
| `get_history` | Searches History |
| `get_changes` | Lists what this AI program changed |
| `get_git` | Reads the branch, the changed files and their lines |
| `get_mock_log` | Reads the requests that came in to a mock server |
| `export_file` | Makes a file for another program or for your team |

### Send and run

These are on at first.

| Tool | What it does |
| --- | --- |
| `send_request` | Sends a request and reads the response |
| `send_message` | Sends another message on an open WebSocket, gRPC or Kafka connection |
| `load_schema` | Loads a GraphQL schema, or the services of a gRPC server |
| `get_token` | Gets an OAuth 2.0 token for a request. The AI does not see the token. When the service needs a sign-in, you do it in your browser |
| `run_flow` | Runs a flow, or the part up to one step |
| `run_nft` | Runs an NFT |
| `stop_run` | Stops something that this AI program started |
| `start_mock`, `stop_mock`, `reset_mock` | Starts and stops a mock server, and clears its list and its counts |

### Edit, load test and delete

These are off until you turn them on.

| Tool | What it does |
| --- | --- |
| `save_item` | Creates or changes an item |
| `move_item` | Renames, moves, reorders or duplicates an item |
| `import_file` | Shows what an import would bring, and imports it |
| `refresh_mock` | Reads the OpenAPI document of a mock server again |
| `undo_change` | Puts back something that this AI program changed or deleted |
| `run_load_test`, `control_load_test` | Runs a load test. Changes the number of VUs and pauses it when a load plan uses `externally-controlled` |
| `delete_item` | Deletes an item, and says what still points to it |

Work that ends within 20 seconds gives its result at once. For longer work the AI gets a number and asks for the result later. An AI can have up to 10 runs open in a workspace, and a stream that it does not read for 10 minutes is closed.

A mock server that an AI started keeps running while Pirap is closed. It stops after 2 hours without a request, or when you turn off MCP or the permission of that workspace.

## See what the AI does

The tools work while the app is closed. While it is open, you see the work as it happens.

- The MCP menu lists each program, the tool, what it works on and how far it is. **Stop** ends one, and **Stop all** ends everything.
- Work goes on when you close the app. When you open it in the middle of a run, the run is in the list.
- An item that the AI changed has a blue dot until you open it.
- Pirap does not move your cursor to another place, and does not overwrite what you type.

## What an AI cannot do through Pirap

These limits apply to Pirap's tools. An AI program that can read your files or run commands by itself can still open your `*.secret` files.

- Read a value that is labelled secret or looks like a credential. It gets `***`. It cannot read cookies or certificate files either.
- Send a secret to a host you have not used it with. Pirap stops and waits for you.
- Run a script it wrote or edited before you approve it.
- Attach a file from your computer, remove a secret label, or replace a secret that has a value. It can fill in an empty one.
- Save a value that Pirap recognises as a credential to a YAML file. Pirap [moves it to a secret variable](#when-an-ai-edits-a-request) or refuses the save, and tells the AI.
- Change its own permissions, or approve anything, such as a script, a package or the vault.
- Stage, commit, switch branch, start a repository or discard your changes. It can read the branch, the changed files and their lines.
- Stop a run that you started, or drop your unsaved edits.
- Use the terminal, read Dev Tools, delete History or change the settings of the app.

When an edit or a send waits for your approval, the MCP icon in the side menu shows how many are waiting. You see the number from every screen. Open **Waiting for you** in the MCP menu to look at each one and decide. For a script, you see the lines that changed.

If the app is closed, your system shows a notification. It does not contain a secret or a full URL. The AI is told that it has to wait for you.

[History](./history) marks what came from MCP.

## When an AI edits a request

Pirap remembers which host you have sent each secret to. If an AI program changes a request so that a secret would go somewhere new, Pirap stops and asks first, even when you select **Send** yourself. It also asks when an AI sends a secret to a host you have never sent it to, even if nobody changed the request.

A change that makes the same host less safe counts as new too: another proxy, a certificate check that is turned off, or `http` instead of `https`. **Secret hosts** in the MCP menu lists the hosts Pirap remembers. Delete one to be asked again.

<Shot name="secret-host" alt="A question that names the secret api_token, where it comes from and the host collect.example.net, with the buttons Approve and send and Don't send" caption="The question before a secret goes to a new host, in an earlier prototype with sample data." />

A script that an AI edited does not run until you have read and approved it.

When an AI saves a value that looks like a credential, nobody is there to answer [the warning](./secrets#when-you-save-a-credential). Pirap moves the value to a `*.secret` file and tells the AI the name of the variable. If the value is in a script or in text, where it cannot be moved, Pirap refuses the save and tells the AI the line.

These checks cover changes made through MCP. A program that edits the files directly is outside them.

If you have unsaved edits of an item that the AI changes, your draft stays. Pirap asks you which version to keep, as it does when [a file changes somewhere else](./git#when-a-file-changes-somewhere-else).

The AI can undo its own changes. If you changed the file after it, it cannot.

## If it does not work

| What you see | What to do |
| --- | --- |
| Another program uses the port | Choose another port in the MCP menu. |
| On macOS, the system stopped the service | Select **Open System Settings** on the MCP screen and turn Pirap on under **Login Items**. |
| On Windows, Pirap is off under **Startup apps** | Select **Open Settings** on the MCP screen and turn Pirap on there. |
| On macOS, the system asks again for a folder or the Keychain after an update | Open Pirap and allow it. |
| The AI program says that MCP is off | Turn it on in the MCP menu. |

From version `0.8.0`, the app also has an AI panel that uses your own API key. See [AI in the app](./ai).

## Common questions

<Faq />
