import { memo } from "react";
import { Handle, Position } from "@xyflow/react";
import type { Node, NodeProps } from "@xyflow/react";
import type { BoxContent } from "@lab/services/canvas/sampleFlow";

type StepContent = Exclude<BoxContent, { kind: "loop" }>;

type StepNodeType = Node<{ content: StepContent }, "step">;

const PILL = "size-full justify-center rounded-full border font-semibold text-xs";
const CARD = "size-full gap-2 rounded-[11px] border-[1.5px] bg-(--panel) pr-3 text-left";
const NUMBER = "font-(family-name:--mono) text-xs text-(--muted)";

const renderContent = (content: StepContent) => {
  switch (content.kind) {
    case "start":
      return <span>{content.title}</span>;

    case "fail":
      return (
        <>
          <span className="canvas-icon canvas-icon-stop bg-(--red)" />
          <b className="font-semibold">{content.title}</b>
        </>
      );

    case "request":
      return (
        <>
          <span className="flex w-8 self-stretch items-center justify-center rounded-l-[9px] border-r border-(--line) bg-(--sunk)">
            <span className="canvas-icon canvas-icon-globe bg-(--accent)" />
          </span>

          <span className={NUMBER}>{content.number}</span>

          <span className="grid min-w-0 leading-tight">
            <b className="truncate font-semibold">{content.title}</b>
            <small className="truncate text-xs text-(--muted)">
              <b className={content.method === "GET" ? "mr-1 text-(--accent)" : "mr-1 text-(--amber)"}>{content.method}</b>
              {content.note}
            </small>
          </span>
        </>
      );

    case "condition":
    case "wait":
      return (
        <>
          <span className={`${NUMBER} pl-3`}>{content.number}</span>
          <span className={content.kind === "wait" ? "canvas-icon canvas-icon-clock bg-(--violet)" : "canvas-icon canvas-icon-branch bg-(--violet)"} />

          <span className="grid min-w-0 leading-tight">
            <b className="truncate font-semibold">{content.title}</b>
            {content.kind === "condition" ? <small className="truncate text-xs text-(--muted)">{content.note}</small> : null}
          </span>
        </>
      );

    default: {
      const _exhaustive: never = content;

      return _exhaustive;
    }
  }
};

const shapeOf = (content: StepContent): string => {
  switch (content.kind) {
    case "start":
      return `${PILL} bg-(--tint) text-(--accent)`;

    case "fail":
      return `${PILL} gap-2 bg-(--panel)`;

    case "request":
    case "condition":
    case "wait":
      return CARD;

    default: {
      const _exhaustive: never = content;

      return _exhaustive;
    }
  }
};

const StepNode = memo(function StepNode({ id, data: { content }, selected }: NodeProps<StepNodeType>) {
  return (
    <div data-node-id={id} className={`flex items-center ${shapeOf(content)} ${selected ? "border-(--accent)" : "border-(--line)"}`}>
      {content.kind !== "start" ? <Handle type="target" position={Position.Top} /> : null}
      {renderContent(content)}
      {content.kind === "condition" ? (
        <>
          <Handle type="source" id="yes" position={Position.Bottom} />
          <Handle type="source" id="no" position={Position.Right} />
        </>
      ) : content.kind !== "fail" ? (
        <Handle type="source" position={Position.Bottom} />
      ) : null}
    </div>
  );
});

StepNode.displayName = "StepNode";

export { StepNode };
export type { StepContent, StepNodeType };
