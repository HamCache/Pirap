import { memo, useCallback, useRef, useState } from "react";
import { addEdge, Background, BackgroundVariant, MarkerType, MiniMap, Panel, ReactFlow, useEdgesState, useNodesState } from "@xyflow/react";
import type { Connection, Edge, ReactFlowInstance, Viewport } from "@xyflow/react";
import { sampleFlow } from "@lab/services/canvas/sampleFlow";
import type { FlowBox, FlowLink } from "@lab/services/canvas/sampleFlow";
import { LoopNode } from "./LoopNode";
import type { LoopNodeType } from "./LoopNode";
import { StepNode } from "./StepNode";
import type { StepNodeType } from "./StepNode";
import "@xyflow/react/dist/style.css";
import "./canvas.css";

type CanvasNode = StepNodeType | LoopNodeType;

type Snapshot = { nodes: CanvasNode[]; edges: Edge[] };

const MIN_ZOOM = 0.25;
const MAX_ZOOM = 2;

const NODE_TYPES = { step: StepNode, loop: LoopNode };
const EDGE_DEFAULTS = { type: "smoothstep", markerEnd: { type: MarkerType.ArrowClosed } };
const MINIMAP_SIZE = { width: 132, height: 104 };
const OPENING_VIEW = { nodes: [{ id: "start" }, { id: "step-5" }], maxZoom: 1 };
const TOOL = "min-w-8 rounded-[7px] px-2 py-1 hover:bg-(--tint) hover:text-(--accent) disabled:opacity-45";

const LABELS = { yes: "Yes", no: "No" } as const;

const isBranch = (input: string | null | undefined): input is keyof typeof LABELS => input === "yes" || input === "no";

const toNode = ({ id, parentId, x, y, width, height, content }: FlowBox): CanvasNode => {
  const node = {
    id,
    position: { x, y },
    width,
    height,
    ariaLabel: content.title,
    ...(parentId && { parentId, extent: "parent" as const }),
  };

  return content.kind === "loop" ? { ...node, type: "loop", data: { content } } : { ...node, type: "step", data: { content } };
};

const toEdge = ({ id, from, to, branch }: FlowLink): Edge => ({
  id,
  source: from,
  target: to,
  ...(branch && { sourceHandle: branch, label: LABELS[branch] }),
});

const FLOW = sampleFlow();
const FIRST_NODES = FLOW.boxes.map(toNode);
const FIRST_EDGES = FLOW.links.map(toEdge);

const FlowCanvas = memo(function FlowCanvas() {
  const [nodes, setNodes, onNodesChange] = useNodesState<CanvasNode>(FIRST_NODES);
  const [edges, setEdges, onEdgesChange] = useEdgesState(FIRST_EDGES);
  const [instance, setInstance] = useState<ReactFlowInstance<CanvasNode, Edge> | null>(null);
  const [percent, setPercent] = useState(100);
  const [past, setPast] = useState<Snapshot[]>([]);

  const dragStart = useRef<Snapshot | null>(null);

  const takeSnapshot = useCallback((): Snapshot | null => {
    if (!instance) return null;

    return { nodes: instance.getNodes().map((node) => ({ ...node, dragging: false })), edges: instance.getEdges() };
  }, [instance]);

  const remember = useCallback((snapshot: Snapshot | null) => {
    if (snapshot) setPast((steps) => [...steps, snapshot]);
  }, []);

  const startDrag = useCallback(() => {
    dragStart.current = takeSnapshot();
  }, [takeSnapshot]);

  const stopDrag = useCallback(
    (_event: unknown, _node: CanvasNode, dragged: CanvasNode[]) => {
      const snapshot = dragStart.current;
      const hasMoved = dragged.some(({ id, position }) =>
        snapshot?.nodes.some((node) => node.id === id && (node.position.x !== position.x || node.position.y !== position.y)),
      );
      if (hasMoved) remember(snapshot);
    },
    [remember],
  );

  const connect = useCallback(
    (connection: Connection) => {
      remember(takeSnapshot());
      const { sourceHandle } = connection;
      const label = isBranch(sourceHandle) ? LABELS[sourceHandle] : undefined;

      setEdges((current) => addEdge({ ...connection, id: crypto.randomUUID(), ...(label && { label }) }, current));
    },
    [remember, takeSnapshot, setEdges],
  );

  const undo = useCallback(() => {
    const last = past.at(-1);
    if (!last) return;
    setNodes(last.nodes);
    setEdges(last.edges);

    setPast(past.slice(0, -1));
  }, [past, setNodes, setEdges]);

  const showZoom = useCallback(({ zoom }: Viewport) => setPercent(Math.round(zoom * 100)), []);

  const zoomIn = useCallback(() => void instance?.zoomIn(), [instance]);
  const zoomOut = useCallback(() => void instance?.zoomOut(), [instance]);
  const fit = useCallback(() => void instance?.fitView(), [instance]);

  return (
    <main data-view="canvas" className="size-full">
      <ReactFlow
        nodes={nodes}
        edges={edges}
        nodeTypes={NODE_TYPES}
        defaultEdgeOptions={EDGE_DEFAULTS}
        defaultMarkerColor={null}
        onNodesChange={onNodesChange}
        onEdgesChange={onEdgesChange}
        onConnect={connect}
        onNodeDragStart={startDrag}
        onNodeDragStop={stopDrag}
        nodeDragThreshold={0}
        onInit={setInstance}
        onViewportChange={showZoom}
        fitView
        fitViewOptions={OPENING_VIEW}
        minZoom={MIN_ZOOM}
        maxZoom={MAX_ZOOM}
        panOnScroll
        zoomOnScroll={false}
        zoomOnPinch
        deleteKeyCode={null}
        attributionPosition="top-right"
      >
        <Background variant={BackgroundVariant.Dots} gap={20} size={2} />

        <Panel position="bottom-left" className="flex items-center gap-1 rounded-[11px] border border-(--line) bg-(--panel) p-1">
          <button type="button" className={TOOL} aria-label="Zoom out" onClick={zoomOut}>
            −
          </button>
          <output className="min-w-12 text-center">{percent}%</output>
          <button type="button" className={TOOL} aria-label="Zoom in" onClick={zoomIn}>
            +
          </button>
          <button type="button" className={TOOL} onClick={fit}>
            Fit
          </button>
          <button type="button" className={TOOL} onClick={undo} disabled={past.length === 0}>
            Undo
          </button>
        </Panel>

        <MiniMap pannable zoomable style={MINIMAP_SIZE} />
      </ReactFlow>
    </main>
  );
});

FlowCanvas.displayName = "FlowCanvas";

export { FlowCanvas };
