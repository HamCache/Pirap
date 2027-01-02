---
title: Stage and commit
description: The Git menu lists the changed files of your workspace, shows their lines, and commits the ones you stage. Pirap asks before it commits a value that looks like a secret.
planned: 1
faq:
  - q: Can Pirap push, or switch branch?
    a: It never pushes. It switches branch when you press the button in the branch window. Use your own git tool for everything else.
  - q: Do my git hooks run?
    a: Yes. Pirap commits with the git program on your computer, so your hooks, your name and your signing key work as usual. It has no way to skip a hook.
  - q: Why is my source code not in the list?
    a: The Git menu shows only the files of the workspace, which are the pirap folder and the .gitignore file beside it. Pirap never commits your code.
---

# Stage and commit

The **Git** menu shows what you changed in the workspace since the last commit. Open it from the menu on the left, or with <kbd>⌘</kbd><kbd>7</kbd>, its shortcut in the first order of the menus. If you move the menus, the shortcut is the place of **Git** in your order. The list follows what you do in other git tools too.

<Shot name="commit" alt="The Git menu: three staged files and two changed files on the left, the changed lines of dev.yaml on the right, and a commit message field with a Commit button below" caption="The Git menu, in an earlier prototype with sample data." />

**Changes** lists the changed files, and **Graph** shows the commits and branches of the repository. When nothing has changed, the screen shows the last commit and how many commits are not pushed.

If the folder has no git repository, press **Initialize Git** first. It runs `git init` in the workspace folder and commits nothing.

## Make a commit

1. Select a file to see its changed lines.
2. Select the plus beside the file, or press <kbd>⇧</kbd><kbd>↩</kbd>, to stage it. The minus takes it out again.
3. Type a message under the lines. <kbd>↩</kbd> starts a new line.
4. Select **Commit**, or press <kbd>⌘</kbd><kbd>↩</kbd>.

The commit goes to the branch named beside the button. A message then shows the number of files and the short ID of the commit.

The button beside **Changes** and **Graph** switches between a list and a tree. In the tree, the plus of a folder stages every file in it. Pirap remembers your choice.

If you staged files outside the workspace in another tool, they stay staged and are not in this commit. Pirap says how many it leaves out.

Pirap does not show the lines of a binary file, or of a change over 1 MB or 20,000 lines. You can still stage and commit it.

## When a value looks like a secret

Before each commit, Pirap checks the staged files and the commit message for values that look like credentials. If it finds one, nothing is committed until you answer.

<Shot name="commit-secret" alt="A message above the commit field: currency_api_key in staging.yaml looks like a secret, with the buttons Open in Environment and Not a secret, commit" caption="The question before a commit, in an earlier prototype with sample data." />

- **Open in Environment** takes you to the variable. Label it as [secret](./secrets), save, and stage the file again.
- **Not a secret, commit** commits the files as they are.
- **Commit anyway** takes its place when the value is in the message. Change the message instead if the value is a real secret.

Your answer counts only for this message and what is staged now. If one of them changes, Pirap asks again. Files that are too large to check are named in the same question.

Private files, such as `*.secret`, are never committed. If another tool staged one, Pirap refuses the commit and tells you how to take it out.

## Discard a change

Select the discard button at the left of the plus, or press <kbd>⌘</kbd><kbd>⌫</kbd>. Pirap names the file and asks first, every time.

- A changed file goes back to the staged version, and your changed copy goes to the Trash, which is the Recycle Bin on Windows.
- A new file goes to the Trash.
- A deleted file comes back.

If Pirap cannot move a file to the Trash, it changes nothing. Folders, staged files, files with a conflict and secret files have no discard button. A draft you have not saved stays.

## When a commit does not work

Your message and your staged files stay, so you can fix the problem and select **Commit** again.

| Message | What to do |
| --- | --- |
| A hook did not pass | Read what the hook printed, fix the file and stage it again. |
| git does not know your name and email | Run the two `git config` commands in the message. |
| A merge or rebase is in progress | Finish or abort it in your git tool. |
| Another git program is working here | Wait until it is done, then try again. |
| Another tool moved the branch at the same time | The commit is made. Look at the graph before you go on, because the commit may not be where you expect it. |

If a hook takes longer than a second, a **Stop** button appears. A stopped commit changes nothing. If the commit was already made when you stopped it, Pirap says so.

A `post-commit` hook can stage files or commit again. This needs git 2.54 or later.

If a hook adds a secret or a private file to the commit, Pirap tells you after the commit. Take it out before you push.

## If you quit

- While a commit runs, Pirap asks. If you do not answer, it quits when the commit is done. If the commit fails, it stays open and shows why.
- **Stop it and quit** ends git and the hook first. This takes at most 5 seconds.
- A commit message is kept for each workspace and branch until you quit. Pirap asks before you lose one.

If you open another workspace while a commit runs, the commit goes on, and a message tells you how it ended. A commit that had not started yet is not made, and Pirap says so.

## Common questions

<Faq />
