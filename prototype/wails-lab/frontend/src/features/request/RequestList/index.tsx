import { memo, useCallback, useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { DRAFTS, SAMPLE_ROWS, SELECTED_ROW_ID } from "@lab/services/request/sampleRequests";
import type { SampleRow } from "@lab/services/request/sampleRequests";
import chevron from "./icons/chevron.svg";
import collection from "./icons/collection.svg";
import flow from "./icons/flow.svg";
import folder from "./icons/folder.svg";
import importIcon from "./icons/import.svg";
import plus from "./icons/plus.svg";

const ROW_BLOCK_SIZE = 30;

const mask = (url: string) => ({ maskImage: `url("${url}")` });

const CONTAINER_ICONS = { collection: mask(collection), folder: mask(folder), flow: mask(flow) };

const CHEVRON = mask(chevron);
const PLUS = mask(plus);
const IMPORT = mask(importIcon);

const rowContent = (row: SampleRow) => {
  if (row.kind === "request") {
    return (
      <>
        <span className={`method ${row.method}`}>{row.method}</span>
        <span className="name-text">{row.name}</span>
      </>
    );
  }

  return (
    <>
      <span className={row.isOpen ? "ic twist" : "ic twist shut"} style={CHEVRON} aria-hidden="true" />
      <span className={`ic kind-${row.kind}`} style={CONTAINER_ICONS[row.kind]} aria-hidden="true" />
      <span className="name-text">{row.name}</span>
      {row.kind === "flow" ? <span className="flow-tag">Flow</span> : null}
    </>
  );
};

const RequestList = memo(function RequestList() {
  const scroller = useRef<HTMLDivElement>(null);
  const getScrollElement = useCallback(() => scroller.current, []);
  const estimateSize = useCallback(() => ROW_BLOCK_SIZE, []);
  const virtualizer = useVirtualizer({ count: SAMPLE_ROWS.length, getScrollElement, estimateSize, overscan: 6 });

  return (
    <>
      <div className="side-actions">
        <button type="button" className="btn">
          <span className="ic" style={PLUS} aria-hidden="true" />
          สร้าง
        </button>

        <button type="button" className="btn">
          <span className="ic" style={IMPORT} aria-hidden="true" />
          Import
        </button>
      </div>

      <h2 className="side-head">
        <span className="dot" />
        ร่าง <small>{DRAFTS.length}</small>
      </h2>

      {DRAFTS.map((draft) => (
        <button type="button" className="row" key={draft.name}>
          <span className={`method ${draft.method}`}>{draft.method}</span>
          <span className="name-text">{draft.name}</span>
        </button>
      ))}

      <h2 className="side-head">Collections</h2>

      <div className="side-scroll" data-bench="list" ref={scroller}>
        <ul className="tree" aria-label="Collections" style={{ blockSize: virtualizer.getTotalSize() }}>
          {virtualizer.getVirtualItems().map((item) => {
            const row = SAMPLE_ROWS[item.index];
            if (!row) return null;

            return (
              <li
                key={row.id}
                className={`tree-item depth-${row.depth}`}
                style={{ transform: `translateY(${item.start}px)` }}
                aria-posinset={item.index + 1}
                aria-setsize={SAMPLE_ROWS.length}
              >
                <button type="button" className="row" aria-current={row.id === SELECTED_ROW_ID ? "true" : undefined}>
                  {rowContent(row)}
                </button>
              </li>
            );
          })}
        </ul>
      </div>
    </>
  );
});

RequestList.displayName = "RequestList";

export { RequestList };
