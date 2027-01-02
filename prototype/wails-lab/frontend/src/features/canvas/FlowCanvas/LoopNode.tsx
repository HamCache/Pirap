import { memo } from "react";
import { Handle, Position } from "@xyflow/react";
import type { Node, NodeProps } from "@xyflow/react";
import type { BoxContent } from "@lab/services/canvas/sampleFlow";

type LoopContent = Extract<BoxContent, { kind: "loop" }>;

type LoopNodeType = Node<{ content: LoopContent }, "loop">;

const LoopNode = memo(function LoopNode({ id, data: { content }, selected }: NodeProps<LoopNodeType>) {
  return (
    <div
      data-node-id={id}
      className={`size-full rounded-[11px] border-[1.5px] border-dashed bg-(--violet)/5 ${selected ? "border-(--accent)" : "border-(--violet)"}`}
    >
      <Handle type="target" position={Position.Top} />

      <div className="flex items-start gap-2 px-3 pt-2">
        <span className="font-(family-name:--mono) text-xs text-(--muted)">{content.number}</span>
        <span className="canvas-icon canvas-icon-repeat bg-(--violet)" />

        <span className="grid min-w-0 leading-tight">
          <b className="truncate font-semibold">{content.title}</b>
          <small className="truncate text-xs text-(--muted)">{content.note}</small>
        </span>
      </div>

      <Handle type="source" position={Position.Bottom} />
    </div>
  );
});

LoopNode.displayName = "LoopNode";

export { LoopNode };
export type { LoopNodeType };
