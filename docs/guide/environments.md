---
title: Environments
description: An environment is a named set of variables. Pirap imports them from .env, .envrc, Cargo, Docker Compose, JSON and YAML, and exports them to .env, JSON and Postman.
planned: 1
faq:
  - q: Does importing .envrc run its commands?
    a: No. Pirap only reads plain assignments. It skips a command and lists its line, so you can see what was left out.
  - q: What happens when the .env file changes after an import?
    a: Pirap shows how many variables changed. You compare the two and choose which values to take. Nothing changes until you do.
  - q: Does Pirap read a source file that a teammate imported?
    a: Not until you agree to it on your computer. Importing the file yourself counts as agreeing.
  - q: Which value wins when a variable is set in several places?
    a: A value a script sets for one send comes first, then the environment, the folder, the collection and last the global value. A value that a script stored on this computer is used before the value in the file of the same place. Flows add a level of their own in version 0.5.0.
---

# Environments

An environment is a named set of variables, such as `dev` or `staging`. One is active at a time, and you choose it at the top right of the window. [Requests](./requests) use the active one: <code v-pre>{{base_url}}</code> in a request becomes the value of `base_url` when you send it.

<Shot name="environment" alt="The Environment screen: a list of environments, and the variables of dev with their values, types and sources" caption="The Environment screen, in an earlier prototype with sample data." />

## Make an environment

1. Open **Environment** in the menu on the left.
2. Select **New environment**, type a name and press <kbd>↩</kbd>.
3. Select **Add variable**, then type a name and a value.
4. Select **Save**.

Select a name or a value in the table to change it. Press <kbd>↩</kbd> to keep the edit or <kbd>esc</kbd> to leave it.

Select **Use this environment** to make the one on the screen active.

## Change a variable or an environment

Right-click a variable, or select **…** at the end of its row:

- **Rename** changes the name.
- **Turn off** keeps the variable but does not use it.
- **Label as secret** moves the value to the `*.secret` file when you save. **Remove secret label** puts it in the YAML file, which git stores.
- **Delete** removes the variable when you save.

Right-click an environment in the list, or select **…** in its header:

- **Rename** changes the name that Pirap shows. The file keeps its name.
- **Duplicate** copies the saved file and its secrets.
- **Delete** asks first, then deletes the YAML file. If that file is committed, git can bring it back. Pirap also deletes the `*.secret` file, and those secrets cannot come back. It keeps the `*.secret` file when another branch may use it.

## Save your changes

An edited environment is a [draft](./git#drafts) until you select **Save**. The header shows how many edits it has. If you change every value back, the draft is gone.

If a value looks like a credential and has no secret label, Pirap [asks before it saves](./secrets#when-you-save-a-credential).

## Import variables

Select **Import**, choose the kind of file and check the list. Pirap fills in the file when it finds one in the workspace folder.

| Source | What Pirap reads |
| --- | --- |
| `.env` files, any name | Every variable |
| `.envrc` | Plain assignments |
| `.cargo/config.toml` | The `[env]` table. A `relative` path becomes a full path |
| Docker Compose | The `environment` of one service, which you choose |
| JSON and YAML | Names and values at the top level |

<Shot name="env-import" alt="The import screen: four variables from a .env file, each marked as new, changed or the same, and two of them already labelled secret" caption="Importing a .env file, in an earlier prototype with sample data." />

- Each variable is marked **New**, **Changed** or **Same**. Clear a checkbox to leave one out.
- Values that look like credentials are already labelled [secret](./secrets). You can change the label here.
- A reference such as `${HOST}` stays as text. Pirap does not fill it in.
- Lines that Pirap skipped are listed with their numbers.
- A file can be up to 5 MB.

The import goes into the draft, so select **Save** to keep it.

## When the source file changes

Pirap remembers the file an environment came from and watches it. When the file changes, a message says how many variables differ. Select **Review and choose** to compare, or **Later** to hide the message. A variable that is no longer in the file keeps its value.

The environment's YAML file names its source, so a file you get through git can name a path you never chose. Pirap does not read or watch that path until you select **Read this file** on your computer. Your own imports count, and Pirap remembers them for each workspace. If a link inside the workspace leads to a file outside it, Pirap does not read that file. Choose the real file instead.

## Export variables

Select **Export** and choose `.env`, JSON or a Postman environment. You see every name and what the file will hold before you choose where to save it.

<Shot name="env-export" alt="The export window: eight variables, five of them written with an empty value because they are secrets or likely credentials" caption="Exporting without secrets, in an earlier prototype with sample data." />

- **Leave secrets out** is the first choice. The file has every name, and secrets have an empty value. The same goes for values that look like credentials.
- **Include secrets** writes the real values, unencrypted. Only your account can read that file. Do not commit it.
- A variable that is off is left out of `.env` and JSON files. A name that `.env` cannot hold is left out too. The window lists both.

## Edit the YAML file

You can also change the file in an editor or a script. Pirap shows the result at once.

```yaml
pirap: 1
name: dev
variables:
- name: base_url
  value: http://localhost:3000
- name: old_host
  value: http://localhost:2999
  enabled: false
- name: api_token
  secret: true
```

A variable with `secret: true` has no `value` line. Until you type its value in the app, Pirap shows **No value on this computer**. The value then goes to the `*.secret` file.

If Pirap cannot read the file, it names the line and leaves the file alone.

## Variables of the whole workspace

From version `0.2.0`, a variable can also belong to the whole workspace. Every collection can use it, in every environment. It is the last place Pirap looks, so a variable with the same name in the environment, the folder or the collection is used first.

<Planned :phase="3" />

Open **Environment** in the menu on the left and select **Global**, above your environments. Its page works like the page of an environment: add, change, turn off and delete variables, label them as secret, then select **Save**. Global cannot be renamed, duplicated or deleted, and it is not used or exported by itself. [Importing](./import-export) a Postman globals file adds its variables.

<Shot name="global" alt="The page of Global variables, above the environments in the side panel" caption="The page of Global variables. Picture from an earlier prototype." />

The first save makes `pirap/globals.yaml`. Secret values go to `pirap/globals.secret`.

You can also set one from the **Global** box of [the card of a variable](./requests#see-the-current-value), or with `pm.globals.set` in a [script](./scripts). A value that a script sets stays on this computer until you select **Save to Global**.

## Values from scripts

<Planned :phase="2" />

When a [script](./scripts) sets a variable, the value goes to a `*.local` file on this computer and its type is **This computer only**. It is used instead of the value in the YAML file. It reaches the YAML file, and so git, only when you select **Save to environment**.

If the variable is labelled as secret, or the value looks like a credential, it goes to the `*.secret` file instead. **Save to environment** then adds only the name to the YAML file.

To go back to the value in the file, choose **Delete script value** in the menu of the variable. A value you type and save also replaces the script's value.

## Environments from other tools

From version `0.3.0`, the [import window](./import-export) also brings in the environments of Postman, Insomnia and Bruno.

## Common questions

<Faq />
