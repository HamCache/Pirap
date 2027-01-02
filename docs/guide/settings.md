---
title: Settings
description: Pirap's settings cover the language, the theme, the sidebar width and how much history to keep. They belong to the app, not to a workspace.
planned: 1
faq:
  - q: Which languages does Pirap have?
    a: English and Thai. It starts in English, whatever language your computer uses.
  - q: Are settings shared with my team?
    a: No. They are in a folder of your own account and apply to every workspace on this computer.
---

# Settings

Open **Settings** at the bottom of the menu on the left, or press <kbd>⌘</kbd><kbd>,</kbd>. A change applies at once.

## General

| Setting | Choices | At first |
| --- | --- | --- |
| Language | English or Thai. Names and data you typed are not translated | English |
| Theme | System, Light or Dark | Light |
| Sidebar width | 180 to 420 px. Drag the edge of the sidebar, or double-click it to reset | 238 px |
| Changed files | Select the button beside **Changes** and **Graph** in the [**Git** menu](./commit) | List |
| Sidebar shown | Select the button before the workspace name, or press <kbd>⌘</kbd><kbd>B</kbd> | Shown |
| Order of the menus on the left, from version `0.2.0` | Drag a menu, press <kbd>⌥</kbd><kbd>↑</kbd> or <kbd>⌥</kbd><kbd>↓</kbd> while it has the focus, or right-click it. **Reset order** in the right-click menu goes back to the first order | Request, Flows, NFTs, Load test, History, Environment, Git |

**Mock Server**, **MCP** and **Settings** stay at the bottom of the menu and cannot be moved.

The theme is also at the top right of the window, and the language is in the [bottom bar](#the-bottom-bar).

## The bottom bar

The bar at the bottom of the window has, from left to right, the [git branch](./git#the-branch-window), [Cookies](./requests#cookies) and [Dev Tools](./requests#dev-tools) from version `0.2.0`, the keyboard shortcuts from version `0.3.0`, a button that opens Pirap on GitHub, the language button and the version. Select the version to open **Settings**.

The window cannot be smaller than 900 × 624.

## About

**About Pirap** shows the version, the licences of Pirap and the libraries in it, and where the settings file is.

## History

<Shot name="settings" alt="The History settings: 38 MB of 500 MB used, limits of 90 days and 500 MB, and a button to delete entries older than 30 days" caption="The History settings, in an earlier prototype with sample data." />

| Limit | Range | At first |
| --- | --- | --- |
| Keep for up to | 1 to 3,650 days | 90 days |
| Size up to, for each workspace | 10 to 10,000 MB | 500 MB |

When either limit is reached, Pirap deletes the oldest entries and records that in [History](./history). If a new limit would delete entries in the open workspace, Pirap says how many and asks first.

**Delete old entries now** removes entries older than the age you choose, or all of them, in the open workspace. Deleted entries cannot be restored.

## The settings file

Settings are in `settings.yaml`, in the folder of Pirap for your account:

| System | Folder |
| --- | --- |
| macOS | `~/Library/Application Support/Pirap/` |
| Windows | `%LocalAppData%\Pirap\` |
| Linux | `$XDG_CONFIG_HOME/pirap/`, which is `~/.config/pirap/` when it is not set |

If Pirap cannot read the file, it names the line, uses the defaults and deletes no old history. Fix the file and Pirap reads it again when you come back to the window.

If you change a setting before that, Pirap keeps a copy of the old file beside the new one. A file from a newer Pirap stays as it is, and your change lasts until you quit.

The same folder holds your answers for each workspace:

- the values you marked as not a credential, stored as hashes
- the import sources you agreed to read
- from version `0.2.0`, the hosts you approved, and the files you chose to send
- from version `0.2.0`, the collections that can use the [vault](./scripts#vault), and the hosts that a [page of a script](./scripts#visualizer) can use

From version `0.7.0`, it will also hold the settings of [MCP](./mcp): the port, the workspaces you allow and the scripts you approved.

## Keyboard shortcuts

[Search and keyboard](./keyboard) lists every shortcut.

## Common questions

<Faq />
