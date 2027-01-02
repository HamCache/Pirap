import { lazy, memo, Suspense } from "react";
import type { ComponentType } from "react";
import type { View } from "@lab/core/libs/readView";
import { RenderedSignal } from "@lab/app/RenderedSignal";

const SCREENS = {
  request: lazy(async () => ({ default: (await import("@lab/features/request/RequestScreen")).RequestScreen })),
  editor: lazy(async () => ({ default: (await import("@lab/features/editor/ScriptEditor")).ScriptEditor })),
  canvas: lazy(async () => ({ default: (await import("@lab/features/canvas/FlowCanvas")).FlowCanvas })),
  assistant: lazy(async () => ({ default: (await import("@lab/features/assistant/Assistant")).Assistant })),
} satisfies Record<View, ComponentType>;

type LabProps = { view: View };

const Lab = memo(function Lab({ view }: LabProps) {
  const Screen = SCREENS[view];

  return (
    <Suspense fallback={null}>
      <Screen />
      <RenderedSignal view={view} />
    </Suspense>
  );
});

Lab.displayName = "Lab";

export { Lab };
