---
title: Git branches and drafts
description: Pirap follows the git branch of your workspace folder within a second, and keeps unsaved drafts with their branch. It switches only when you press the button, and never overwrites your changes.
planned: 1
faq:
  - q: Can Pirap switch branches for me?
    a: Yes. Select a branch in the branch window and press Switch to this branch. Pirap never forces a switch, so git refuses one that would overwrite your changes.
  - q: What happens to my unsaved edits when I switch branch?
    a: They are stored as drafts of the branch where you made them. Switch back and they are there again.
  - q: Does Pirap work without git?
    a: Yes. Drafts and history work in any folder. Press Initialize Git when you want branches.
---

# Git branches and drafts

When you switch branch in Pirap, a terminal or an editor, Pirap loads that branch's files and the screen changes within a second. You do not reload anything. A message names the new branch and says how many drafts were kept or brought back.

## The branch window

Select the branch name at the bottom left of the app. A window opens with every local branch, how many drafts each one has, and the git graph.

<Shot name="branches" alt="The branch window: three branches with their draft counts beside a git graph, a button to open the folder in VS Code, and a button to switch to the selected branch" caption="The branch window with another branch selected, in an earlier prototype with sample data." />

- **Search branches** finds a branch by name.
- Choosing a branch highlights its line in the graph. It does not switch to it.
- **Switch to this branch** runs `git switch`. It switches the whole repository, not only the workspace.
- **Open in VS Code** opens the workspace folder in VS Code. Pirap says so when it does not find VS Code on this computer.
- When files are not committed, a line above the graph counts them and opens the [Git menu](./commit).
- The graph loads 200 commits at a time as you scroll.

The window closes when the switch succeeds, when you press its close button, or when you open the Git menu from it. While it is open, the rest of the app waits.

If the switch takes longer than a second, a **Stop** button appears. It stops a git hook that runs after the switch. It never stops git while git changes your files.

Commit the lines Pirap adds to `.gitignore`, for example in the [Git menu](./commit) when the workspace is the top folder of the repository. While they are uncommitted, git can refuse to switch branch, and the window tells you to commit them first.

## When git refuses to switch

Pirap runs a plain `git switch`. It never forces it and never puts your changes in a stash. When git refuses, the branch stays the same, and the window stays open with the reason and what git printed.

| Reason | What to do |
| --- | --- |
| Files that are not committed would be overwritten | Commit them, then switch again. The window names the files. |
| Files that git does not keep are in the way | Move them away, then switch again. |
| A merge or rebase is in progress | Finish or abort it in your git tool. |
| The branch is open in another folder | Use that folder, or switch it to another branch first. |

## Start using git

In a folder without a repository, the [Git menu](./commit) and the branch window have the button **Initialize Git**. It runs `git init` in the workspace folder and commits nothing. Your drafts move to the new branch. If the folder is already in a repository, the button is not there.

Pirap cannot read a repository that uses git's `reftable` format, and says so in the window. **Initialize Git** never makes one, also when your git settings ask for it.

## Drafts

A draft is an edit you have not saved. It belongs to the branch where you started it.

- Pirap writes a draft to disk as you edit, so it survives closing the app.
- Switching branch puts the old branch's drafts aside and brings back those of the new one.
- Drafts are in `pirap/drafts/`, in one folder for each branch. Git ignores them.
- A draft follows the branch's name. If you rename a branch, its drafts stay under the old name. They return when a branch has that name again.
- If Pirap cannot write your drafts, for example because the disk is full, it asks before it quits or opens another workspace. Choose **Stay** to keep them.

## When a file changes somewhere else

If you have no draft of that item, Pirap shows the new version at once. If you have one, Pirap keeps both and asks.

<Shot name="draft-conflict" alt="A message above the variables: dev.yaml changed outside Pirap and your draft is kept, with the buttons Use the file and Keep my draft" caption="A file that changed while it had a draft, in an earlier prototype with sample data." />

- **Use the file** discards your draft.
- **Keep my draft** keeps it. The next **Save** then replaces the file.

If the file was deleted, the choices are **Discard my draft** and **Keep my draft**.

## Runs and tabs

<Planned :phase="2" />

- Each branch keeps its own open [request](./requests) tabs. They return when you switch back or start Pirap again.
- Closing a tab that has a draft asks first. **Discard changes** drops the draft, **Keep as draft** leaves it under **Drafts** in the sidebar, and **Save** saves it.
- A request that is being sent finishes with the data it started with, even if you switch branch. Its response stays with the branch you sent it from.

## Common questions

<Faq />
