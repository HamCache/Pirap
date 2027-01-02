import { memo } from "react";

const Assistant = memo(function Assistant() {
  return <main data-view="assistant" />;
});

Assistant.displayName = "Assistant";

export { Assistant };
