---
title: Install
description: Pirap will be a DMG file on GitHub Releases, one for Apple silicon and Intel Macs. How to install it, check the download and open it the first time.
planned: 1
faq:
  - q: Can I install Pirap today?
    a: No. The first DMG comes with version 0.1.0, at the end of phase 1.
  - q: Why does macOS warn me when I open Pirap?
    a: The app is not notarized by Apple, because the project has no Apple Developer certificate yet. macOS shows the warning for every downloaded app without one.
  - q: Does Pirap update itself?
    a: No. Download the new DMG and replace the app. Your workspaces are in your own folders, so replacing the app does not touch them.
---

# Install

Each version of Pirap will be one DMG file on [GitHub Releases](https://github.com/HamCache/Pirap/releases). The same file will run on Apple silicon and Intel Macs with macOS 13 or later. No version is released yet: these steps apply from `0.1.0`.

## Install the app

1. Download `Pirap-<version>.dmg` from the latest release. You can [check the download](#check-the-download) before you open it.
2. Open it and drag **Pirap** to **Applications**.
3. Open Pirap. macOS says it cannot verify the app. Close the message.
4. Open **System Settings**, then **Privacy & Security**. Next to the message about Pirap, select **Open Anyway** and confirm. The button is there for about an hour after step 3.

You do steps 3 and 4 once for each version you download.

## Check the download

Every release also has a checksum file. Put both files in one folder and run this there, with the version you downloaded:

```sh
shasum -a 256 -c Pirap-0.1.0.dmg.sha256
```

`OK` means your file matches the one in the release.

## Remove it

On the [MCP](./mcp) screen, uninstall Pirap from each AI program and turn the server off. Then move Pirap from Applications to the Trash. Your workspaces stay where they are. The app's own settings are in `~/Library/Application Support/Pirap/`.

## Common questions

<Faq />
