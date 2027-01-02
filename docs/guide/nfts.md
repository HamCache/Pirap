---
title: NFTs (non-functional tests)
description: In Pirap an NFT is a non-functional test. It runs your flows and checks response time, error rate, response size and basic security against limits you set.
planned: 4
faq:
  - q: Does NFT mean non-fungible token here?
    a: No. In Pirap, NFT means non-functional test.
  - q: How is an NFT different from a load test?
    a: An NFT runs flows a few times and checks them against limits. A load test sends requests many times to see how the server copes.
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

How Pirap counts:

- The time a step waits for a message is not part of the response time. The report shows it on its own.
- An error is also a gRPC status that is not zero, a GraphQL response with `errors`, and a wait that ran out of time.
- The TLS check covers every type of request that uses TLS. The checks for headers and `401` cover HTTP and GraphQL.
- If the server cannot be reached, the NFT fails with an error rate of 100%, and the other checks are marked **Not checked**.
- An expired certificate fails the TLS check, and the other checks show **Not checked**.

## Make one

1. Open the NFTs menu and create a test.
2. Choose one or more [flows](./flows).
3. Under **Criteria**, select **Add criterion** for each limit. It can apply to one step, to every step or to the whole flow.
4. Set **Rounds per flow**.
5. Run it and read the results.

An NFT uses the flow itself, not a copy, so it always runs the latest version, including edits you have not saved. The NFT itself is a [draft](./git#drafts) until you save it. Flows run without an NFT too.

## Export the results

When a run has ended or stopped, select **Export results as HTML**. You can export an older run from [History](./history) too.

Choose where to save it. The report is one HTML file that opens in any browser without a network, like the [load test report](./load-tests#export-the-results) of version `0.6.0`. You can print it or save it as a PDF.

- **In the report:** the result of each check, each flow and each step, with the number of rounds. It also names the environment, the git branch and commit, and the versions of Pirap and your system with the number of CPU cores.
- **Left out:** URLs, headers, bodies, the values a flow passes between steps, the name of your computer and your user name.
- **Hidden:** a secret, or a value that looks like a credential, shows as `***` anywhere in the report.

A check that could not run is marked **Not checked**, never as passed. If you stop a run yourself, its report says so and does not count it as passed or failed.

## Common questions

<Faq />
