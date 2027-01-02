---
title: Flows
description: A Pirap flow connects copies of requests on a canvas, passes values such as a login token between steps, and supports conditions, loops, delays and steps in parallel.
planned: 4
faq:
  - q: Does editing a step change the original request?
    a: No. A step is a copy. When the original changes, the step shows a badge and you choose what to take from it.
  - q: Are passed values saved?
    a: Not in the flow's file, which holds only their names, where they come from and where they are used. History keeps the response of each step, up to 1 MB, with secrets hidden.
  - q: Can a step wait for a WebSocket, SSE, gRPC or Kafka message?
    a: Yes. You choose which message ends the step, and later steps can use its values. Webhooks cannot be a step.
  - q: Can I show a flow to someone without Pirap?
    a: Yes. Export it as a picture, a Mermaid diagram, or a document in HTML or Markdown.
  - q: Do steps run in parallel?
    a: Only inside a Parallel frame. Everywhere else, steps run one at a time along the lines.
---

# Flows

A flow connects requests on a canvas and runs them in order. Each request box is a copy, with settings of its own. Other boxes add conditions, loops, delays and lanes that run together.

<Shot name="flows" alt="The Flows canvas: request boxes joined by lines, with a condition and a panel of values shared between steps" caption="Design draft of the Flows screen." />

## Build one

1. Add a box for the type of request you need: HTTP, GraphQL, gRPC, WebSocket, SSE or Kafka. Then choose a request of that type from the tree of collections. Pirap copies it into the flow, and the original stays as it is.
2. Drag from one box to the next to connect them.
3. Select a box to change its settings for this flow.
4. Select **Run flow**. Each box shows whether it passed, and the run is saved in [History](./history).

You can choose from any collection, including another flow's, but not from the flow you are editing. Webhooks cannot be chosen. If a connected box has no request yet, **Run flow** stops and shows you which one.

Every step uses the environment selected at the top right of the app. To change a step's URL or body, select **Open in Request**. The change applies only to this flow.

A new flow also gets a collection of its own, which you can see in the [Request](./requests#collections) sidebar. Renaming the flow renames that collection, and deleting the flow deletes it. Pirap asks first. The requests you copied from stay, and an [NFT](./nfts) that uses the flow fails until you take the flow out of it.

Everything you can drag can also be done from a menu or the keyboard. An edited flow is a [draft](./git#drafts) until you save it, like a request.

### When the original request changes

The step shows **Source changed**. Select **View changes** to compare the two, tick the parts you want, and select **Pull**. Values you set in the flow stay unless you tick them.

## Blocks

| Block | What it does |
| --- | --- |
| Start | Marks where the run begins |
| Request | Sends its copy of a request, or [waits for a message](#wait-for-a-message) |
| Condition | Continues along "yes" or "no" |
| Loop | Repeats the steps inside its frame, up to a limit |
| Parallel | Runs up to 10 lanes at the same time, and continues when all are done |
| Delay | Waits before the next step |
| End as failed | Stops the flow and marks it failed |

An exit connects to one box. A line cannot go backwards or cross a frame, so use a loop to repeat. A box that is not connected does not run, and it says so. When an exit leads nowhere, the flow ends there as passed.

In a script, `setNextRequest` can jump to a later step in the same frame and lane, and `setNextRequest(null)` ends the run. A jump backwards or into another frame fails.

A run uses what is on the screen, including edits you have not saved. You cannot edit the flow while it runs.

## Run steps in parallel

Put a **Parallel** frame on the canvas and give it one lane for each path. The lanes start together, and the flow continues after the frame when the last one finishes.

- If a lane fails, the others finish first and then the frame fails. You can choose to stop them at once instead.
- A value saved in one lane is available after the frame, but not in the other lanes. Two lanes cannot save the same name.
- History keeps the results of every lane.

## Pass values between steps

Take a value from the response of one step and use it in a later one. A login token is the common case.

1. Select the later step and the field, such as `Authorization`.
2. Select **Use a value from an earlier step**, or type <code v-pre>{{</code>.
3. Choose the value. The list is in groups by step, shows what each value was in the last run, and puts names that match the field first.

If the flow has not run yet, there is nothing to choose from. **Run to step** sends the requests up to that step for real and fills the list.

Values can come from the body, a header, a cookie, the status, a message, or a script that used `pm.variables.set`. They exist only during that run. The responses they came from stay in [History](./history). A value that looks like a secret is hidden on the screen and in History.

A value you type in a secret field, such as `X-Api-Key`, goes to a `*.secret` file, not to the flow's file.

### When a value may be missing

If the earlier step might not run, for example because it is behind a condition, you choose what happens:

- **Stop before sending**, which is the choice at first
- leave the field out
- use a value you type
- use a value of another step

**Run flow** checks these choices before it sends anything. If one is missing, it opens that field.

### Which value is used

When a name exists in several places, Pirap uses the first of these: a value of this run, the environment, the flow, the folder, the collection and the whole workspace. The folder and the collection are those of the original request.

## Wait for a message

A WebSocket, SSE, gRPC stream or Kafka step can get many messages. **This step ends when** says which one you need:

- **A message matches**, for example when `status` equals `paid`. This is the choice at first.
- **Enough messages arrive.**
- **The stream closes.** Kafka does not have this one.

The message that ends the step is its response, so later steps can use its values. Pirap then closes the connection.

**Wait at most** is 30 seconds at first. When the time is up, or the stream closes too early, the step fails.

A WebSocket step sends the text in **Message** once, when it connects. A gRPC step that streams from your side sends all the messages saved in the request.

A message can arrive before the flow reaches the step. Set **Start listening** to an earlier step to catch it. Pirap holds up to 1,000 messages for a step, and more than that fails it.

## Loops

A loop repeats the steps in its frame until a condition is true, or up to a number of rounds.

A step can use a value of the round before it, such as the cursor of a page. Choose **From the previous round**. In the first round there is no such value. Pirap leaves the field out, unless you type a value or choose one from before the loop. A part of the URL cannot be left out.

If the previous round did not give the value, the step fails and nothing is sent. To end the loop there instead, choose **Stop the loop when it is missing**. Steps after the loop get the values of the last round.

If you draw a line backwards, Pirap offers to put the steps in a loop.

## Export to share

**Export** makes a picture or a document of the flow for people who do not have Pirap.

| Choice | Options |
| --- | --- |
| **Detail** | **Overview**, where you can rename or hide steps, or **Detailed** |
| **Show as** | **Flowchart**, **Sequence diagram** or **Document** |
| Format of a diagram | PNG, SVG or Mermaid |
| Format of a document | HTML or Markdown |

A document also names the git branch and the collections that the requests came from. You see a preview before you save or copy. The flow itself does not change.

The export leaves out headers, bodies, the addresses of servers, the values you typed in fields and the values of a run. The values that conditions compare stay in. Secrets show as `***`, and Pirap warns about text that looks like one.

An export cannot be imported again. To share a flow that others can run, commit it.

## Common questions

<Faq />
