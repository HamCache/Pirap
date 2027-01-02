import { memo, useEffect } from "react";
import { Events } from "@wailsio/runtime";

type RenderedSignalProps = { view: string };

const RenderedSignal = memo(function RenderedSignal({ view }: RenderedSignalProps) {
  useEffect(() => {
    const elements = document.querySelectorAll("main *").length;

    Events.Emit("lab:rendered", { view, elements }).catch((error: unknown) => console.info("No Wails window listens", error));
  }, [view]);

  return null;
});

RenderedSignal.displayName = "RenderedSignal";

export { RenderedSignal };
