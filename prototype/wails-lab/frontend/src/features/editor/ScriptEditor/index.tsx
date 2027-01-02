import { memo, useCallback } from "react";
import { createScriptEditor } from "@lab/core/libs/monaco/client";

const ScriptEditor = memo(function ScriptEditor() {
  const attach = useCallback((host: HTMLDivElement) => createScriptEditor(host), []);

  return (
    <main data-view="editor" className="h-full bg-[var(--panel)]">
      <div ref={attach} className="h-full" />
    </main>
  );
});

ScriptEditor.displayName = "ScriptEditor";

export { ScriptEditor };
