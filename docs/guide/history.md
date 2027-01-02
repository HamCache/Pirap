---
title: History
description: Pirap's History is an append-only record of who did what, when and on which branch, with secret values left out.
planned: 1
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

<Shot name="history" alt="The History screen: a list of events with the time, who did it, the old and new values and the branch, and the details of the selected one" caption="The Workspace tab, in an earlier prototype with sample data." />

## What is recorded

History has one tab for each kind of work.

The **Workspace** tab records:

- Environment and branch switches
- Added, changed and removed variables of an environment, and from version `0.2.0` of the whole workspace, and saved and deleted environments
- Imports and exports
- Secrets of those variables that were viewed or copied, without their values
- Discarded drafts of environments
- Changed limits and deleted history

From version `0.2.0`, the **Request** tab records:

- Each request you sent, with its status, time, size and how many tests passed
- Why a request was stopped, was not sent or got no response
- Requests, folders and collections that were saved or deleted
- Changed variables, viewed or copied secrets, and discarded drafts of requests, folders and collections

Select an entry to see its details, such as each variable that differs between two environments. Requests that a script sends with `pm.sendRequest` have no entry. They are in the [Dev Tools](./requests#dev-tools) until you quit.

## See or reopen an old request

<Planned :phase="2" />

Select a request in the **Request** tab:

- **View full request and response** opens the headers and bodies in a window, where you can search and copy them. History keeps up to 1 MB of a body. It does not keep files or content that is not text.
- **Open in new tab** opens the request as an unsaved one. Nothing is sent until you select **Send**. Its secrets are empty, so fill them in first. **Save** starts at the folder that the old request is in.

## Filter the list

The sidebar filters by period, by who did it, and by branch. History opens on **Today**, so choose a longer period to see older entries.

## Limits

- An entry stores up to 1 MB.
- Entries are kept for 90 days or 500 MB in each workspace. [Settings](./settings#history) changes both and deletes old entries.
- If the disk is full, Pirap keeps new entries in memory, tells you, and writes them when there is space.
- If git tracks a history file, Pirap [stops writing](./secrets#when-git-tracks-a-private-file) until you fix it.

## Secrets

Secret values are hidden, and so are values that look like a credential but have no label, unless you marked them as not a credential. Headers that carry a login or cookies, such as `Authorization` and `Cookie`, always show `***`.

## The other tabs

**Flows**, **NFTs** and **Load test** are on the screen and stay empty until their features are released. **Mock** comes with its own version.

| Tab | What it will record | Version |
| --- | --- | --- |
| Mock | Mock servers you created, changed or deleted. Starting, stopping and the requests that come in are not recorded | `0.4.0` |
| Flows | Flow runs with the response of each step, up to 1 MB for a step, and changes | `0.5.0` |
| NFTs | Test runs, their results and changed limits | `0.5.0` |
| Load test | Load test runs | `0.6.0` |

From version `0.7.0`, an entry made by an AI program names it, such as "MCP: Claude Code", and you can filter by it.

## Common questions

<Faq />
