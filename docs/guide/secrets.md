---
title: Secrets
description: Pirap keeps secret values in *.secret files that stay out of git, hides them in history and MCP answers, and warns before you save a credential to a file git tracks.
planned: 1
faq:
  - q: Are secrets encrypted?
    a: No. A *.secret file is a plain file in your workspace that git ignores. Protect it as you protect a .env file.
  - q: Can an AI program read a secret through MCP?
    a: No. MCP answers always show *** in place of a secret value.
  - q: Do secrets appear in History?
    a: No. History shows that a secret was viewed or copied, but never its value. If you label a value as secret later, the screen hides it in older entries, while the older file keeps it until that entry expires.
  - q: What happens when I type an API key straight into a header?
    a: Pirap warns you when you save. You can move the key to a secret variable, save it as it is, or mark it as not a credential.
---

# Secrets

A secret is a variable you label as secret. Its value is stored in a `*.secret` file that git ignores, and the environment's YAML file holds only its name.

## Where secrets are kept

| Value | Stored in |
| --- | --- |
| Secret variables of an environment | `environments/<name>.secret` |
| Secret variables of a collection, a folder or the workspace | A `*.secret` file beside its YAML file |
| Passwords and tokens in the Auth tab | A `*.secret` file beside the request |
| Credentials you move when you save a request | A `*.secret` file of the collection |
| Credentials you move when you save a flow | `flow.secret` in the flow's folder |
| Proxy password | A `*.secret` file beside the request |
| Credentials in a draft | A `*.secret` file beside the draft |
| OAuth 2.0 tokens | A `*.secret` file |
| Cookies | `cookies.secret` |
| The [script vault](./scripts#vault) | `vault.secret` |
| Credentials found during an import | A `*.secret` file, and listed in the import report |

When a script sets a variable whose name or value looks like a credential, Pirap labels it as secret and stores it the same way.

## When you save a credential

Sometimes a password or key is typed straight into a header, a URL, a body or a variable without a secret label. Before Pirap saves such a value to a YAML file, it lists what it found and asks you. It asks in a folder without git too, because the folder can be shared or added to git later.

<Shot name="secret-save" alt="A warning that lists an X-Api-Key header and a partner_key body field, each with the variable it would move to, and the buttons Save as it is, Cancel and Move 2 and save" caption="Design draft: the warning before a credential is saved to a file git tracks." />

- **Move 2 and save** puts each value in a secret variable of the collection, and the request uses those variables. It still sends the same values. The number on the button is how many values will move. In an environment, the button is **Label as secret and save**, and the variable keeps its name.
- **Save as it is** saves the value to YAML. Pirap warns again the next time you save it. Renaming, moving or copying the request does not warn again.
- **Not a credential** leaves the value where it is. Pirap does not warn about that value again on this computer, unless it changes. History and MCP answers show it.

In a flow, the value moves to a secret variable of that flow. In a saved set of headers, it moves to a secret variable of the workspace. If the name is already used for another value, Pirap adds a number to it.

A script, the Docs tab and descriptions cannot hold a `{{variable}}`. Pirap names the line and leaves the text as it is, so you can replace the value yourself. In a script, use `pm.collectionVariables.get("name")`.

Before you save, a value that looks like a credential is kept in the draft's `*.secret` file.

A value you save as it is still counts as a secret everywhere else: History, MCP answers and the reports of load tests and NFTs show `***`. An export asks first, and Pirap asks before an AI sends it to a new host.

A moved value stays on your computer. Teammates who use the same workspace enter their own.

Warnings in environments come in phase 1, in requests in phase 2, and in flows in phase 4.

## See and copy a value

Secrets show as dots. Select the eye button to see one or the copy button to copy it. The value is hidden again when you leave the screen.

## When an AI edits a request

These checks come with [MCP](./mcp) in phase 6.

Pirap remembers which host you have sent each secret to. If an [AI program](./mcp) changes a request so that a secret would go somewhere new, Pirap stops and asks first, even when you select **Send** yourself. It also asks when an AI sends a secret to a host you have never sent it to, even if nobody changed the request.

<Shot name="secret-host" alt="A question that names the secret and the new host, with Don't send as the safe choice" caption="Design draft: the question before a secret goes to a new host." />

A script that an AI edited does not run until you have read and approved it.

When an AI saves a value that looks like a credential, nobody is there to answer the warning. Pirap moves the value to a `*.secret` file and tells the AI the name of the variable. If the value is in a script or in text, where it cannot be moved, Pirap refuses the save and tells the AI the line.

## Limits

- A credential that was already committed stays in git's history after you move it. Replace it with a new one at the service that issued it.
- A value you save as it is can be read by everyone who can open the workspace folder or its repository.
- A program that can open files in your workspace can read `*.secret` files.
- Pirap guesses which values are credentials from their names and format. It can miss one, and then it saves the value to YAML without a warning. Label it as secret yourself.
- Check the list in the import window for the same reason. A credential Pirap misses can appear in History and in MCP answers until you label it.
- The checks on AI edits cover changes made through MCP. A program that edits the files directly is outside them.

## Common questions

<Faq />
