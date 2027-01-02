import { memo } from "react";

const FlowCanvas = memo(function FlowCanvas() {
  return <main data-view="canvas" />;
});

FlowCanvas.displayName = "FlowCanvas";

export { FlowCanvas };
