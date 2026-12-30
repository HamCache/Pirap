---
title: History
description: Pirap's History is an append-only record of who did what, when and on which branch, in five tabs, with secret values left out.
planned: 1
faq:
  - q: How long is History kept?
    a: 90 days or 500 MB, whichever comes first. You can change both limits.
  - q: Is History shared through git?
    a: No. It is in the workspace folder but git ignores it, so each computer has its own.
  - q: Can I edit an entry?
    a: No, not in the app. You can delete entries, and the deletion is recorded.
---

# History

History records what happened in a workspace. Each entry says who did it, when, on which branch, and what changed from what to what.

<Shot name="history" alt="The History screen: a list of events with the time, the branch and the old and new values" caption="Design draft of the History screen." />

## Five tabs

| Tab | What it records |
| --- | --- |
| Request | Requests sent, with the request and response, and requests saved |
| Flows | Flow runs and changes |
| NFTs | Test runs, their results and changed limits |
| Load test | Load test runs |
| Workspace | Everything else: environment and branch switches, changed variables, imports, and secrets viewed or copied |

## Limits

- An entry stores up to 1 MB of its request and response.
- Entries are kept for 90 days or 500 MB. Both can be changed.
- If the disk is full, Pirap keeps new entries in memory, tells you, and writes them when there is space.

## Secrets

Secret values are hidden, and so are values that look like a credential but have no label, unless you marked them as not a credential. Viewing or copying a secret is recorded without its value.

## Common questions

<Faq />
