---
title: First steps
description: A first session in Pirap. Open a folder, import a .env file, save the environment, commit it, switch branch and send a first request.
planned: 2
faq:
  - q: Does the folder have to be a git repository?
    a: No. Pirap works in any folder. Branch features appear when the folder is in a git repository.
  - q: What does Pirap add to my folder?
    a: One folder named pirap, and lines in your .gitignore that keep secrets, local values, history and drafts out of git.
  - q: Can I send a request?
    a: Step 6 sends one from the example collection, so you need no API of your own.
---

# First steps

In this session you open a project folder, bring in its variables, see Pirap follow your git branch, and send a request. You will need to [install Pirap](./install) first, once there is a version. A project with a `.env` file in a git repository works best.

## 1. Open a folder

Select **Choose folder** and pick the folder of your project, or drop it on the window. Pirap shows the branch, the files it found and what it will create. Select **Open workspace**.

<Shot name="workspace-open" alt="The first window: the folder axum-shop is on the branch feat/checkout, and .env was found" caption="Opening a folder, in an earlier prototype with sample data." :height="810" />

Your folder now has a `pirap/` folder. See [Workspace files](./workspace) for what is in it.

## 2. Import your variables

Open **Environment** in the menu on the left. If Pirap found a `.env` file, select **Import from .env**. If not, select **Create manually**, type `dev`, press <kbd>↩</kbd> and add a variable.

If you have files from Postman or another tool, [import them](./import-export) from version `0.3.0`.

When you import a `.env` file, the list shows each variable, with the likely credentials labelled as secret. Select **Import**. It names your first environment `dev`.

## 3. Save

The header says **Draft**, because nothing is saved yet. Select **Save**. The variables go to `pirap/environments/dev.yaml`, and the secret values go to `dev.secret` beside it.

## 4. Commit

Commit in the [Git menu](./commit), or with your usual git tool:

```sh
git add .gitignore pirap
git commit -m "Add the dev environment"
```

The commit holds `.gitignore` and `dev.yaml`. The secret values, drafts and history are not in it.

## 5. Switch branch

Change a value in Pirap and do not save it. Then switch branch in a terminal:

```sh
git switch -c try-pirap
```

The branch name at the bottom left changes, and your edit is gone from the screen. Go back with `git switch -`, and the draft returns.

Open **History** to see what you did, with the branch of each entry.

## 6. Send your first request

You do not need an API of your own. Open **Request** in the menu on the left. While the workspace has no collection, select **Example collection** under **No collections yet**. Later you can select the same item in the **New** menu.

Pirap writes a collection named **JSONPlaceholder** into your workspace and opens **List posts** in a tab. Nothing is sent yet. Select **Send**, or press <kbd>⌘</kbd><kbd>↩</kbd>, and the posts of one user come back.

Open the **Tests** tab of the response. A script of the request checked the response, and both tests passed. The script also kept the id of the first post, so **Get a post** asks for that post. Select it in the tree and send it.

The requests go to [JSONPlaceholder](https://jsonplaceholder.typicode.com), a free service with made-up data. It only pretends to save, so a request that creates, changes or deletes a post changes nothing there.

Each request is a YAML file in `pirap/collections/`. Commit the collection as you did in step 4, or delete it from its menu in the tree. In **History**, the **Request** tab lists what you sent.

## Next

- [Environments](./environments) covers the other import formats and export.
- [Secrets](./secrets) explains the warning before a credential is saved.
- [Requests](./requests) and [Scripts](./scripts) cover the rest of the Request menu.
- [Status](./status) says when flows and load tests arrive.

## Common questions

<Faq />
