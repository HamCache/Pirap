# Flow canvas with React Flow (@xyflow/react 13.1.0)

Open `/?view=canvas&theme=dark`. 44 Playwright tests pass in webkit and chromium, light and dark.

## What works

- 60 boxes from `sampleFlow`: 48 in the main line (two of them loop frames) and 6 in each loop
- Drag a box and its lines follow; drag from handle to handle to add a line; Yes and No labels
- Pinch (wheel with ctrlKey) zooms from 25% to 200%; a plain wheel pans
- A loop frame moves the boxes in it, and a box cannot leave its loop
- Dot grid, zoom buttons, Fit, Undo and the small map, in the colors of `theme.css`

## What differs from the draft, and what React Flow does not give

- No auto layout, so no "Tidy up". It would need a layout library or our own code
- No undo history. Ours covers moves and new lines; the Delete key is off
- With the default `nodeDragThreshold` (1), a drag loses the distance of the first pointer move
  (12px of a 120px drag in the tests). The canvas sets it to 0, so a click also reports a drag
- A loop frame has a fixed size: it does not grow or shrink with its boxes (`expandParent` not tried)
- Lines are right angles with round corners. The draft's curved lines need a custom edge
- Not built: the dashed data line of the draft, box settings, warnings on a box
- Fit stops at 25%, our limit, so it cannot show all 60 boxes of this tall sample at once

## Size, licence, attribution

- Canvas chunk (React Flow, its store and our canvas code): 253.7 kB raw, 85.6 kB gzip
- Canvas CSS (mostly React Flow's `style.css`): 18.7 kB raw, 3.3 kB gzip
- Licence: MIT
- The "React Flow" link can be hidden with `proOptions={{ hideAttribution: true }}`. MIT does not
  require it, but the authors ask those who hide it to subscribe to React Flow Pro. It is shown here,
  top right

## Recommendation

Use React Flow. Dragging, connecting, zoom, groups and the small map come ready, and what is missing
(layout, undo, edge shapes) is code of ours that any canvas library would leave to us or only partly
cover. Keep the attribution link unless the owner takes the Pro subscription. Speed in the real
window is not measured here: the bench does that.
