---
title: Load tests
description: Pirap load tests one request with k6 executors, stages and thresholds, shows live charts, exports results as HTML, and reads and writes k6 scripts.
planned: 5
faq:
  - q: Does Pirap run k6?
    a: No. The load generator is planned in Rust, as part of the app. The plan can be exported as a k6 script to run with k6.
  - q: How close are the results to k6?
    a: The design requires requests per second within 10% of k6 for its six executors, on the same plan and computer. That test has not been run, because the feature is not built.
  - q: Can I share the results with someone who does not have Pirap?
    a: Yes. Export the run as one HTML file and send it. It opens in any browser.
  - q: Is any k6 executor missing?
    a: None. Pirap also keeps externally-controlled, which k6 removed in version 2.
---

# Load tests

A load test sends one saved request many times, following a plan. The words are the ones used by [k6](https://k6.io/), an open source load testing tool, so a k6 user can read the screen.

<Shot name="load-test" alt="The Load test screen: a ramping-vus plan with live charts for requests per second, response time and errors" caption="Design draft of the Load test screen. The numbers are simulated." />

## Executors

| Executor | What it keeps steady |
| --- | --- |
| `shared-iterations` | A total number of iterations, shared by all VUs |
| `per-vu-iterations` | The iterations of each VU |
| `constant-vus` | The number of VUs |
| `ramping-vus` | VUs that follow stages |
| `constant-arrival-rate` | The iterations started per second |
| `ramping-arrival-rate` | A start rate that follows stages |
| `externally-controlled` | The number of VUs you set by hand while it runs |

A VU is a virtual user: one worker that sends the request, waits and repeats. A run uses the plan on the screen, including edits you have not saved. The plan is a [draft](./git#drafts) until you save it.

Select **Start test** to begin and **Stop** to end early. `sleep` sets a pause after each iteration, and you can turn `pm` scripts off to send more requests.

## Thresholds and checks

A threshold is a limit for the whole run, such as `p(95)<300`. With `abortOnFail`, the run stops when the limit is broken. Each `pm.test` in the request's script counts as a check.

`dropped_iterations` counts iterations that did not run, for example because no VU was free in time.

With `externally-controlled`, a slider changes the number of VUs during the run, up to `maxVUs`, and a button pauses and resumes it.

## Read the results

The charts change every second while the test runs. **View as table** shows the same numbers as text.

A test ends in one of four ways:

| Result | When |
| --- | --- |
| Passed | It finished and every threshold held |
| Failed | It finished and a threshold did not hold |
| Stopped by a limit | A threshold with `abortOnFail` ended it. This counts as failed |
| Stopped by you | It has no verdict |

The requests of a load test are not in [Dev Tools](./requests#dev-tools).

## Export the results

When a run has ended or stopped, select **Export**, then **Results as HTML**. You can export an older run from [History](./history) too.

Choose where to save it. The report is one HTML file that opens in any browser without a network, and you can print it or save it as a PDF.

- **In the report:** the result, thresholds, charts, response times, response counts, checks, the plan and the URL of the request. It also names the environment, the git branch and commit, and the versions of Pirap and macOS with the number of CPU cores.
- **Left out:** the request's headers and body, the name of your computer and your user name.
- **Hidden:** a secret, or a value that looks like a credential, shows as `***` anywhere in the report.

A run that you stop yourself is marked as stopped, not as passed or failed.

## k6 scripts

**Import** reads a k6 script and turns it into a load test. Pirap reads its `options` and runs one round of its code in a sandbox. The script sends no request and reads no file:

- Scenarios, stages, thresholds, `check` and `sleep` go into the plan. Each scenario becomes its own load test.
- The HTTP calls become requests in a collection. A load test uses one request, so if there are several, you choose which one.
- Custom metrics, files, browser steps and code that depends on a response go into the report. Nothing is left out without a line there.

Credentials in the script go to `*.secret` files and are listed in the import report.

**Export**, then **k6 script**, writes the plan as a k6 script. Secrets are written as variable names, not values. k6 2 has no `externally-controlled`, so that plan is exported as `ramping-vus`, with the changes you made in the last run as its stages. If it has never run, the export keeps the starting number of VUs.

## Before you start

Load test only servers you own or have permission to test.

## Common questions

<Faq />
