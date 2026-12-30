---
title: Flows
description: A Pirap flow connects copies of requests on a canvas, passes values such as a login token between steps, and supports conditions, loops, delays and steps in parallel.
planned: 4
faq:
  - q: Does editing a step change the original request?
    a: No. A step is a copy. When the original changes, the step shows a badge and you choose what to take from it.
  - q: Are passed values saved?
    a: No. They exist only during that run. The flow's file holds their names, where they come from and where they are used.
  - q: Do steps run in parallel?
    a: Only inside a Parallel frame. Everywhere else, steps run one at a time along the lines.
---

# Flows

A flow connects requests on a canvas and runs them in order. Each request box is a copy, with settings of its own. Other boxes add conditions, loops, delays and lanes that run together.

<Shot name="flows" alt="The Flows canvas: request boxes joined by lines, with a condition and a panel of values shared between steps" caption="Design draft of the Flows screen." />

## Build one

1. Add a request box and choose a request from the tree of collections. Pirap copies it into the flow, and the original stays as it is.
2. Drag from one box to the next to connect them.
3. Select a box to change its settings for this flow.
4. Select **Run flow**. Each box shows whether it passed, and the run is saved in [History](./history).

You can choose from any collection, including another flow's, but not from the flow you are editing. A step needs one response, so SSE, WebSocket and webhook items cannot be chosen. If a connected box has no request yet, **Run flow** stops and shows you which one.

Every step uses the environment selected at the top right of the app. To change a step's URL or body, select **Open in Request**. The change applies only to this flow.

A new flow also gets a collection of its own, which you can see in the [Request](./requests#collections) sidebar. Deleting the flow deletes that collection.

Everything you can drag can also be done from a menu or the keyboard.

## Blocks

| Block | What it does |
| --- | --- |
| Start | Marks where the run begins |
| Request | Sends its copy of a request |
| Condition | Continues along "yes" or "no" |
| Loop | Repeats the steps inside its frame, up to a limit |
| Parallel | Runs up to 10 lanes at the same time, and continues when all are done |
| Delay | Waits before the next step |
| End as failed | Stops the flow and marks it failed |

An exit connects to one box. A line cannot go backwards or cross a frame, so use a loop to repeat. A box that is not connected does not run, and it says so.

A run uses what is on the screen, including edits you have not saved.

## Run steps in parallel

Put a **Parallel** frame on the canvas and give it one lane for each path. The lanes start together, and the flow continues after the frame when the last one finishes.

- If a lane fails, the others finish first and then the frame fails. You can choose to stop them at once instead.
- A value saved in one lane is available after the frame, but not in the other lanes. Two lanes cannot save the same name.
- History keeps the results of every lane.

## Pass values between steps

Take a value from one step's response and use it in later steps. A login token is the common case:

1. On the login step, save the token from the response body.
2. Choose the steps that need it and the field it goes in, such as `Authorization`.

Values can come from the body, a header, a cookie or the status. A value that looks like a secret is hidden on the screen and in History. If a step needs a value that does not exist, that step fails and its request is not sent.

## Common questions

<Faq />
