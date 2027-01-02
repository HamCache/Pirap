---
title: Secrets
description: Pirap keeps secret values in *.secret files that stay out of git, hides them in history, and warns before you save a credential to a file git can track.
planned: 1
faq:
  - q: Are secrets encrypted?
    a: No. A *.secret file is a plain file in your workspace that git ignores and only your account can read. Protect it as you protect a .env file.
  - q: Do secrets appear in History?
    a: No. History shows that a secret was viewed or copied, but never its value. If you label a value as secret later, the screen hides it in older entries, while the older file keeps it until that entry expires.
  - q: How does a teammate get my secrets?
    a: Not through git. Each person enters their own values, and Pirap shows which variables have no value on this computer.
---

# Secrets

A secret is a variable you label as secret. Its value is stored in a `*.secret` file that git ignores, and the environment's YAML file holds only its name.

## Where secrets are kept

| Value | Stored in |
| --- | --- |
| Secret variables of an environment | `pirap/environments/<name>.secret` |
| Values in a draft that are secret or look like credentials | A `*.secret` file beside the draft, in `pirap/drafts/` |

## When you save a credential

Before Pirap saves a value to a YAML file, it checks whether the value looks like a credential. If it does and has no secret label, Pirap asks. It asks in a folder without git too, because the folder can be shared or added to git later.

<Shot name="secret-save" alt="A window that asks whether to save the credential stripe_key in a workspace file, with the buttons Save as it is, Cancel, and Label as secret and save" caption="The warning before a credential is saved, in an earlier prototype with sample data." />

- **Label as secret and save** puts the value in the `*.secret` file. The variable keeps its name.
- **Save as it is** saves the value to YAML. Pirap warns again the next time you save it.
- **Not a credential** leaves the value where it is. Pirap does not warn about that value again on this computer, unless it changes.
- **Cancel** saves nothing, and your draft stays.

A value you save as it is still counts as a secret elsewhere: History shows `***`, and an export leaves it out unless you choose otherwise. A value you marked as not a credential is shown.

Pirap also asks when a plain value holds a copy of one of your secrets, or when its name is a secret in another environment, whatever the value looks like. A variable that you add under such a name is labelled as secret from the start.

A secret stays on your computer. Teammates who use the same workspace enter their own.

## See and copy a value

Secrets show as dots. Select the eye button to see one or the copy button to copy it. The value is hidden again when you leave the screen. [History](./history) records both, without the value.

## When git tracks a private file

An ignored file can still be in git, for example when someone committed it by force. Before each write to a `*.secret` or `*.local` file, a draft or the history, Pirap checks that git would not take the file. If git would, Pirap writes nothing and tells you.

<Shot name="git-tracked" alt="A message: not saved, because git tracks dev.secret, with a button that copies git rm --cached pirap/environments/dev.secret" caption="A save that Pirap refused, in an earlier prototype with sample data." />

- If git tracks the file, copy the `git rm --cached` command from the message and run it in the workspace folder. The file stays on your disk. Then save again.
- If an ignore rule lets the file in, the message names the line to add to `.gitignore`.

Your draft is kept in the meantime. Pirap changes git only when you press a button for it, such as **Commit** in the [Git menu](./commit).

Pirap also looks for such files when you open a workspace, switch branches or change an ignore file. A message names the first one it finds and what to do.

## When a private file cannot be read

A private file can break, for example when you edit it by hand.

- **Cookies, the vault, a draft or the list of certificate files:** before Pirap writes a new file, it keeps the broken one under a numbered name, such as `cookies.unreadable-1.secret`. The next one that breaks gets the next number. These copies stay out of git.
- **The `*.secret` or `*.local` file of anything else:** Pirap saves nothing and names the file. Repair it, or remove it if you do not need its values.

## Limits

- A credential that was already committed stays in git's history after you move it. Replace it with a new one at the service that issued it.
- A value you save as it is can be read by everyone who can open the workspace folder or its repository.
- A program that runs under your account can read `*.secret` files.
- Pirap guesses which values are credentials from their names and format. It can miss one, and then it saves the value to YAML without a warning. Label it yourself, in the import list or from [the menu of the variable](./environments#change-a-variable-or-an-environment).
- A credential Pirap misses can appear in History until you label it.
- Pirap does not know a secret label that exists only on a branch you have never opened in Pirap on this computer.

## Secrets in requests

<Planned :phase="2" />

A password or key can also be typed straight into a header, a URL or a body. Before Pirap saves such a request, it lists the values that look like credentials. The button **Move 1 and save**, with the number of values, puts each one in a secret variable of the collection. The request still sends the same values.

A script, the Docs tab and descriptions cannot hold a <code v-pre>{{variable}}</code>. Pirap leaves that text as it is, and **Fix it** takes you to the line so you can replace the value yourself. **Save as it is** saves every value to YAML, as it does for an environment.

| Value | Stored in |
| --- | --- |
| Secret variables of a collection, a folder or the workspace | A `*.secret` file beside its YAML file |
| Passwords and tokens in the Auth tab, and the proxy password | A `*.secret` file beside the request |
| Credentials you move when you save a request | A `*.secret` file of the collection |
| OAuth 2.0 tokens | A `*.secret` file beside the YAML file with the Auth settings |
| [Cookies](./requests#cookies) | `cookies.secret` |
| The [script vault](./scripts#vault) | `vault.secret` |

When a script sets a variable whose name or value looks like a credential, Pirap treats it as secret and stores it in a `*.secret` file too.

The first time a secret goes to a host, Pirap [asks before it sends the request](./requests#the-question-before-a-secret-goes-to-a-new-host).

Credentials found during an [import](./import-export) move the same way from version `0.3.0`, and those in a [flow](./flows) go to its `flow.secret` from version `0.5.0`. [MCP](./mcp#when-an-ai-edits-a-request) adds checks for edits by AI programs in version `0.7.0`.

## Common questions

<Faq />
