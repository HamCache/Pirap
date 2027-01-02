---
title: Install
description: There is no download yet. This page describes how the first version will be installed on macOS, Windows and Linux.
planned: 1
faq:
  - q: Why does my system warn me when I open Pirap?
    a: The first versions will not be signed with a paid certificate, because the project does not have one yet. macOS and Windows warn about every downloaded app without one.
  - q: Does Pirap update itself?
    a: No. Download the new version and install it over the old one. Your workspaces are in your own folders, so this does not touch them.
  - q: Can my team use one workspace on different systems?
    a: Yes. The files have names and paths that work on macOS, Windows and Linux.
---

# Install

There is no version to install yet. The first one comes at the end of [phase 1](./status). Each version will be on GitHub Releases for all three systems at the same time.

::: warning Windows and Linux rely on the community
The project has no Windows or Linux computer. Pirap will be built for both, and automated tests will run on both, but nobody will try the app there by hand before a release. Known problems will be listed on this page. If something does not work, [open an issue](https://github.com/HamCache/Pirap/issues) or send a pull request.
:::

| System | Lowest version | File | Processor |
| --- | --- | --- | --- |
| macOS | 13.0 | One `.dmg` | Apple silicon and Intel |
| Windows | 11, and 10 (22H2) without tests | `.exe` installer | x64 or Arm |
| Linux | One with GTK 4 and WebKitGTK 6.0, such as Ubuntu 24.04 | `.AppImage`, `.deb` or `.rpm` | x64 or Arm |

The lowest versions are the plan. [Phase 0](./status) has to check them first.

## macOS

1. Download the `.dmg` file from the latest release. You can [check the download](#check-the-download) before you open it.
2. Open it and drag **Pirap** to **Applications**.
3. Open Pirap. macOS says it cannot verify the app. Close the message without moving the app to the Trash.
4. Open **System Settings**, then **Privacy & Security**. Next to the message about Pirap, select **Open Anyway** and confirm. The button is there for about an hour after step 3.

You do steps 3 and 4 once for each version you download.

## Windows

1. Download the installer for your processor and open it.
2. If Windows shows **Windows protected your PC**, select **More info**, then **Run anyway**.
3. Follow the installer. It also installs Microsoft Edge WebView2 when your computer does not have it.

Pirap uses [Git for Windows](https://git-scm.com/downloads/win) for everything about git. Without it you can still use a workspace, but not its branches and commits.

## Linux

Install the `.deb` or `.rpm` file with the package manager of your system. It also installs the GTK and WebKitGTK packages that Pirap needs.

To run the `.AppImage` instead, allow it to run as a program and open it.

After the first start, follow the [first steps](./first-steps).

## Check the download

Every release also has a checksum file. Put both files in one folder and run the line for your system there, with the name of your file:

```sh
shasum -a 256 -c <file>.sha256   # macOS
sha256sum -c <file>.sha256       # Linux
```

`OK` means your file matches the one in the release. On Windows, compare the checksum file with the output of this line in PowerShell:

```powershell
Get-FileHash <file>
```

## Update

Quit Pirap and install the new version over the old one. Settings and unsaved drafts stay. When [MCP](./mcp) is on, its background service stops for the update and starts again after it.

## Remove it

Quit Pirap. On macOS, move it from Applications to the Trash. On Windows, remove it under **Installed apps** in Settings. On Linux, use your package manager or delete the `.AppImage`.

Your workspaces stay where they are. The app's own [settings](./settings#the-settings-file) stay too, so delete their folder if you want nothing left.

## Common questions

<Faq />
