---
title: Git branches and drafts
description: Pirap follows the git branch of your workspace folder within a second, keeps unsaved drafts with their branch, and only ever reads git.
planned: 1
faq:
  - q: Can Pirap switch branches for me?
    a: No. Pirap reads git and never changes it. The branch panel copies the git switch command, and you run it in your own tool.
  - q: What happens to my unsaved edits when I switch branch?
    a: They are stored as drafts of the branch where you made them. Switch back and they are there again.
  - q: Does a flow or load test stop when I switch branch?
    a: No. A run that has started finishes with the data it started with.
---

# Git branches and drafts

When you switch branch in a terminal or an editor, Pirap loads that branch's files and the screen changes within a second. You do not reload anything.

## The branch panel

Select the branch name at the top of the window to see every branch, how many drafts each one has, and the git graph.

<Shot name="branches" alt="The branch panel: a searchable list of branches beside a git graph of commits, with a button to open the folder in VS Code" caption="Design draft of the branch panel." />

- Choosing a branch highlights its line in the graph. It does not switch to it.
- For another branch, a button copies the `git switch` command.
- **Open in VS Code** opens the workspace folder in the editor.

Commit the lines Pirap adds to `.gitignore`. While they are uncommitted, git can refuse to switch branch, and the panel tells you to commit them first.

## Drafts

A draft is an edit you have not saved. It belongs to the branch where you started it.

- Drafts survive closing the app.
- Closing a tab that has a draft asks whether to discard it, keep it as a draft or save it.
- Switching branch puts the old branch's drafts aside and brings back those of the new one.

## When a file changes somewhere else

If you have no draft of that item, Pirap shows the new version at once. If you have one, Pirap keeps both, marks the conflict and lets you compare before you choose. It does not overwrite either version by itself.

## Common questions

<Faq />
