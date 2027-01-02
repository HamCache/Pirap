import { memo, useEffect } from "react";
import { Events } from "@wailsio/runtime";
import type { View } from "@lab/core/libs/readView";

const DRAWN = {
  request: '[data-bench="list"] [aria-posinset]',
  editor: ".monaco-editor .view-line",
  canvas: "[data-node-id]",
  assistant: "main",
} satisfies Record<View, string>;

const report = (view: View) => {
  Events.Emit("lab:rendered", view).catch((error: unknown) => console.info("No Wails window listens", error));
};

type RenderedSignalProps = { view: View };

const RenderedSignal = memo(function RenderedSignal({ view }: RenderedSignalProps) {
  useEffect(() => {
    let frame = requestAnimationFrame(function look() {
      if (document.querySelector(DRAWN[view])) {
        report(view);

        return;
      }
      frame = requestAnimationFrame(look);
    });

    return () => cancelAnimationFrame(frame);
  }, [view]);

  return null;
});

RenderedSignal.displayName = "RenderedSignal";

export { RenderedSignal };
