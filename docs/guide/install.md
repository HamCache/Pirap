---
title: Install
description: Pirap is one DMG file for Apple silicon and Intel Macs with macOS 13.0 or later. How to install it, check the download and open it the first time.
faq:
  - q: Why does macOS warn me when I open Pirap?
    a: The app is not signed with an Apple Developer certificate or notarized by Apple, because the project does not have one yet. macOS shows the warning for every downloaded app without them.
  - q: Does Pirap update itself?
    a: No. Download the new DMG and replace the app. Your workspaces are in your own folders, so replacing the app does not touch them.
  - q: Does Pirap run on Windows or Linux?
    a: No. It is a macOS app, and version 1.0 will be too.
---

# Install

Each version of Pirap is one DMG file on [GitHub Releases](https://github.com/HamCache/Pirap/releases/latest). The same file runs on Apple silicon and Intel Macs with macOS 13.0 or later.

## Install the app

1. Download `Pirap-<version>.dmg` from the latest release. You can [check the download](#check-the-download) before you open it.
2. Open it and drag **Pirap** to **Applications**.
3. Open Pirap. macOS says it cannot verify the app. Close the message without moving the app to the Trash.
4. Open **System Settings**, then **Privacy & Security**. Next to the message about Pirap, select **Open Anyway** and confirm. The button is there for about an hour after step 3.

You do steps 3 and 4 once for each version you download. Then follow the [first steps](./first-steps).

## Check the download

Every release also has a checksum file. Put both files in one folder and run this there, with the version you downloaded:

```sh
shasum -a 256 -c Pirap-0.1.0.dmg.sha256
```

`OK` means your file matches the one in the release.

## Update

Quit Pirap, download the new DMG and drag the app to **Applications** again. Settings and unsaved drafts stay.

## Remove it

Quit Pirap and move it from Applications to the Trash. Your workspaces stay where they are. The app's own [settings](./settings#the-settings-file) are in `~/Library/Application Support/Pirap/`, so delete that folder too if you want nothing left.

## Common questions

<Faq />
