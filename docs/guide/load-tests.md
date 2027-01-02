---
title: Load tests
description: Pirap load tests a request with k6 executors, stages and thresholds, runs k6 scripts, shows live charts, and exports results as HTML.
planned: 5
faq:
  - q: Does Pirap run k6?
    a: For a k6 script, yes. It runs with the k6 that you installed, version 2.3.0 or later. A load plan does not need k6, because its load generator is part of the app.
  - q: Does Pirap include k6?
    a: No. You install it yourself, for example with Homebrew, winget or the package manager of Linux. Load plans work without it.
  - q: How close are the results to k6?
    a: The design requires requests per second within 10% of k6 for its six executors, on the same plan and computer. Nobody has measured this yet, because the feature is not built.
  - q: Can I share the results with someone who does not have Pirap?
    a: Yes. Export the run as one HTML file and send it. It opens in any browser.
  - q: Is any k6 executor missing?
    a: No. Pirap also keeps externally-controlled, which k6 removed in version 2.
---

# Load tests

A load test sends requests many times, following a plan. The words are the ones used by [k6](https://k6.io/), an open source load testing tool, so a k6 user can read the screen. There are two kinds:

| Kind | What it does | Needs |
| --- | --- | --- |
| Load plan | Sends one saved request. You fill in a form. | Nothing else |
| [k6 script](#k6-scripts) | Runs a script of several steps or scenarios. | k6 on your computer |

Both show live charts and end in the same kind of report. A script adds charts for its own metrics.

Load test only servers you own or have permission to test.

<Shot name="load-test" alt="The Load test screen: a finished run with charts for requests per second, response time and VUs, and two passed thresholds" caption="Design draft of the Load test screen. The numbers are simulated." />

## Executors

This section and the next one describe a load plan. A k6 script sets these in its own code.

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

With `externally-controlled`, a slider changes the number of VUs during the run, up to `maxVUs`, and a button pauses and resumes it. Paused time does not count towards the duration.

## Read the results

The charts change every second while the test runs. **View as table** shows the same numbers as text.

A load plan ends in one of the first four ways. A k6 script has two more:

| Result | When |
| --- | --- |
| Passed | It finished and every threshold held |
| Failed | It finished and a threshold did not hold |
| Stopped by a limit | A threshold with `abortOnFail` ended it. This counts as failed |
| Stopped by you | It has no verdict |
| Failed by the script | The script called `test.abort()` or `test.fail()`. Pirap shows its message |
| Error | The script has an error, or k6 ended abnormally. There is no verdict, and Pirap shows the line if k6 names one |

The requests of a load test are not in [Dev Tools](./requests#dev-tools).

## Export the results

When a run has ended or stopped, select **Export**, then **Results as HTML**. You can export an older run from [History](./history) too.

Choose where to save it. The report is one HTML file that opens in any browser without a network, and you can print it or save it as a PDF.

- **In the report:** the result, thresholds, charts, response times, response counts and checks. For a load plan, it also holds the plan and the URL of the request. It names the environment, the git branch and commit, and the versions of Pirap and your system with the number of CPU cores.
- **Left out:** the request's headers and body, the name of your computer and your user name.
- **Hidden:** a secret, or a value that looks like a credential, shows as `***` anywhere in the report.

A run that you stop yourself is marked as stopped, not as passed or failed.

## k6 scripts

A k6 script is an ordinary `.js` or `.ts` file in the workspace. Pirap adds nothing to it, so the same file runs with `k6 run` in a terminal or in CI. There you pass the variables with `-e` and the secrets with `--secret-source`.

Create a script from a template and edit it in Pirap, with completion for the names of k6. A new script is saved in `loadtests/`.

To run one, install k6 2.3.0 or later, as [its install page](https://grafana.com/docs/k6/latest/set-up/install-k6/) says for your system. Pirap looks in your `PATH` and in the usual folders of your system. You can also choose the file in Settings.

Pirap starts k6 for you and shows the results. Groups, checks, custom metrics, data files, gRPC, WebSocket, browser tests and several scenarios all work, because k6 itself runs the script. Browser tests also need Chrome. The charts can show one scenario at a time.

**Run settings** has the choices that k6 takes on its command line: which scenarios to run, one trial iteration of a single scenario, tags, skipping `setup`, `teardown` or thresholds, and more outputs. Type any other option of `k6 run` in **More arguments**. Pirap refuses a few of them and says why: those that it uses itself, and those that would open k6 to other programs, write logs with secrets, leave the run waiting, read a k6 config file or send results to a cloud.

Pirap does not hide secrets in the extra outputs. It refuses an output file in the workspace that git does not ignore.

**Stop** lets the script run its `teardown`. The button then becomes **End now**, which ends k6 at once.

### Trust a script

k6 does not limit what a script can do. A script can read, create and replace your files, and send data and secrets over the network.

Pirap asks before it runs a script for the first time, and lists what it can see in the text: code files, files that the script opens, code from the internet, extensions and outputs. Your own edits in Pirap do not bring the question back. A change from outside does, such as a pull, a branch switch or an AI program.

A script can load files in ways that Pirap cannot see, so Pirap watches more than the script and names the file that changed:

- Every file that git tracks in the repository, and in any repository around it or inside it.
- Every other file that Pirap can see the script use.

Pirap does not notice a change in a file elsewhere when the script builds the file name as it runs.

Pirap asks before every run when the script imports code from the internet, or when it cannot read a git repository for the workspace.

k6 downloads an extension only if you allow it for that script.

### Variables and secrets

Pirap passes the variables of the environment in `__ENV`, except names that can control k6 or your system, such as `K6_*` and `PATH`. Secrets are not there. Read a secret with `k6/secrets`, so that it stays out of the command and the logs:

```js
import secrets from 'k6/secrets';

export default async function () {
  const key = await secrets.get('SHOP_KEY');
}
```

Pirap passes the secrets that the script names in `secrets.get()`. Tick any other secret that it needs.

k6 takes secrets of one line only. Pirap names a secret of several lines, such as a PEM key, before the run.

### Live charts

To draw the charts, k6 writes every measurement, which takes some of its speed. In two early runs of 5 seconds on one computer, with 50 VUs at full speed, k6 sent about 12% fewer requests. Turn **Live charts** off to get the highest load. The summary at the end stays.

### Import a script

- **Use this script as it is** copies the script and the files it uses from the same folder into the workspace. You choose which files from other folders to copy. Pirap names any file that it cannot find.
- **Convert it to a load plan** reads its `options` and runs one round of its code in a sandbox, which sends no request and reads no file. A load plan uses one request, so if there are several, you choose which one. Each scenario becomes its own load plan. What cannot be converted goes into a report, such as custom metrics, files, browser steps and code that depends on a response.

Credentials in a converted script go to `*.secret` files. In a script that you keep as it is, Pirap names the line. When you ask, it moves the value to a `*.secret` file and changes the code to `secrets.get()`.

### Export as a k6 script

You can export a load plan, a request, a folder, a collection or a [flow](./flows). Save the script as a file, or create a load test from it. Secrets are written as names, not values.

Pirap does not convert `pm` scripts, Kafka, SSE, or kinds of authentication that k6 does not have. A report lists each part that is left out, and a comment marks its place in the script.

A load plan that uses `externally-controlled` is exported as `ramping-vus`, because k6 2 does not have that executor. The changes you made in the last run become its stages. If the plan has never run, the export keeps the starting number of VUs.

### What is not there

Pirap has no button for Grafana Cloud k6 or for a load from several computers. The script is an ordinary file, so you can start those yourself in a terminal.

## Common questions

<Faq />
