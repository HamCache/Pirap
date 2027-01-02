import { memo } from "react";

const ScriptEditor = memo(function ScriptEditor() {
  return <main data-view="editor" />;
});

ScriptEditor.displayName = "ScriptEditor";

export { ScriptEditor };
