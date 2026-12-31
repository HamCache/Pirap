---
title: History
description: Pirap's History is an append-only record of who did what, when and on which branch, with secret values left out.
faq:
  - q: How long is History kept?
    a: 90 days or 500 MB for each workspace, whichever comes first. You can change both limits in Settings.
  - q: Is History shared through git?
    a: No. It is in the workspace folder but git ignores it, so each computer has its own.
  - q: Can I edit an entry?
    a: No, not in the app. You can delete old entries, and the deletion is recorded.
---

# History

History records what happened in a workspace. Each entry says who did it, when, on which branch, and what changed from what to what.

<Shot name="history" alt="The History screen: a list of events with the time, who did it, the old and new values and the branch, and the details of the selected one" caption="The Workspace tab, with sample data. Entries from MCP come in version 0.6.0." />

## What is recorded

Version `0.1.0` fills the **Workspace** tab:

- Environment and branch switches
- Added, changed and removed variables, and saved environments
- Imports and exports
- Secrets that were viewed or copied, without their values
- Discarded drafts
- Changed limits and deleted history

Select an entry to see its details, such as each variable that differs between two environments.

## Filter the list

The sidebar filters by period, by who did it, and by branch. History opens on **Today**, so choose a longer period to see older entries.

## Limits

- An entry stores up to 1 MB.
- Entries are kept for 90 days or 500 MB in each workspace. [Settings](./settings#history) changes both and deletes old entries.
- If the disk is full, Pirap keeps new entries in memory, tells you, and writes them when there is space.
- If git tracks a history file, Pirap [stops writing](./secrets#when-git-tracks-a-private-file) until you fix it.

## Secrets

Secret values are hidden, and so are values that look like a credential but have no label, unless you marked them as not a credential.

## The other tabs

**Request**, **Flows**, **NFTs** and **Load test** are on the screen and stay empty until their features are released.

| Tab | What it will record | Version |
| --- | --- | --- |
| Request | Requests sent, with the request and response, and requests saved | `0.2.0` |
| Flows | Flow runs and changes | `0.4.0` |
| NFTs | Test runs, their results and changed limits | `0.4.0` |
| Load test | Load test runs | `0.5.0` |

## Common questions

<Faq />
