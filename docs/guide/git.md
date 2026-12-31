---
title: Git branches and drafts
description: Pirap follows the git branch of your workspace folder within a second, and keeps unsaved drafts with their branch. It never switches branch for you.
faq:
  - q: Can Pirap switch branches for me?
    a: No. The branch panel copies the git switch command, and you run it in your own tool.
  - q: What happens to my unsaved edits when I switch branch?
    a: They are stored as drafts of the branch where you made them. Switch back and they are there again.
  - q: Does Pirap work without git?
    a: Yes. Drafts and history work in any folder. Press Initialize Git when you want branches.
---

# Git branches and drafts

When you switch branch in a terminal or an editor, Pirap loads that branch's files and the screen changes within a second. You do not reload anything. A message names the new branch and says how many drafts were kept or brought back.

## The branch panel

Select the branch name at the top of the window to see every local branch, how many drafts each one has, and the git graph.

<Shot name="branches" alt="The branch panel: three branches with their draft counts beside a git graph, a button that copies git switch main, and a button to open the folder in VS Code" caption="The branch panel with another branch selected, with sample data." />

- Choosing a branch highlights its line in the graph. It does not switch to it.
- For another branch, a button copies the `git switch` command.
- **Open in VS Code** opens the workspace folder in the editor.
- When files are not committed, a line above the graph counts them and opens the [Git menu](./commit).
- The graph loads 200 commits at a time as you scroll.

Commit the lines Pirap adds to `.gitignore`, for example in the [Git menu](./commit) when the workspace is the top folder of the repository. While they are uncommitted, git can refuse to switch branch, and the panel tells you to commit them first.

Pirap cannot read a repository that uses git's `reftable` format, and says so in the panel.

## Drafts

A draft is an edit you have not saved. It belongs to the branch where you started it.

- Pirap writes a draft to disk as you edit, so it survives closing the app.
- Switching branch puts the old branch's drafts aside and brings back those of the new one.
- Drafts are in `pirap/drafts/`, in one folder for each branch. Git ignores them.
- A draft follows the branch's name. If you rename a branch, its drafts stay under the old name. They return when a branch has that name again.

## When a file changes somewhere else

If you have no draft of that item, Pirap shows the new version at once. If you have one, Pirap keeps both and asks.

<Shot name="draft-conflict" alt="A message above the variables: dev.yaml changed outside Pirap and your draft is kept, with the buttons Use the file and Keep my draft" caption="A file that changed while it had a draft, with sample data." />

- **Use the file** discards your draft.
- **Keep my draft** keeps it. The next **Save** then replaces the file.

If the file was deleted, the choices are **Discard my draft** and **Keep my draft**.

## Runs and tabs

<Planned :phase="2" />

- Closing a tab that has a draft asks whether to discard it, keep it as a draft or save it.
- A run that has started finishes with the data it started with, even if you switch branch.

## Common questions

<Faq />
