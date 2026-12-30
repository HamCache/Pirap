---
title: NFTs (non-functional tests)
description: In Pirap an NFT is a non-functional test. It runs your flows and checks response time, error rate, response size and basic security against limits you set.
planned: 4
faq:
  - q: Does NFT mean non-fungible token here?
    a: No. In Pirap, NFT means non-functional test.
  - q: How is an NFT different from a load test?
    a: An NFT runs flows a few times and checks them against limits. A load test sends one request many times to see how the server copes.
  - q: What happens if a flow in an NFT is deleted?
    a: The NFT names the missing flow and does not count as passed.
---

# NFTs (non-functional tests)

An NFT is a non-functional test: a set of pass or fail limits for one or more flows. It checks how an API behaves, not whether its answers are correct.

<Shot name="nfts" alt="The NFTs screen: a report with passed and failed checks for two flows" caption="Design draft of the NFTs screen. The results are examples." />

## What it checks

| Check | Example limit |
| --- | --- |
| Response time | 95% of responses within 300 ms |
| Error rate | Under 1% |
| Response size | Under 500 KB |
| Basic security | Security headers are present, TLS is valid, and a call without a token gets `401` |

## Make one

1. Open the NFTs menu and create a test.
2. Choose one or more [flows](./flows).
3. Set the limits and the number of rounds.
4. Run it and read the report.

An NFT uses the flow itself, not a copy, so it always runs the latest version, including edits you have not saved. Flows run without an NFT too.

## Common questions

<Faq />
