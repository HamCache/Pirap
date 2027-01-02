type Method = "GET" | "POST" | "PUT" | "DEL" | "SSE" | "WS";

type Depth = 0 | 1 | 2;

type SampleRow = { id: string; depth: Depth; name: string } & (
  | { kind: "collection" | "folder" | "flow"; isOpen: boolean }
  | { kind: "request"; method: Method }
);

type Entry = SampleRow extends infer Row ? (Row extends SampleRow ? Omit<Row, "id"> : never) : never;

const ROW_TOTAL = 1000;

const SELECTED_ROW_ID = "row-2";

const DRAFTS: { method: Method; name: string }[] = [
  { method: "POST", name: "Create order" },
  { method: "GET", name: "Request ใหม่" },
];

const request = (depth: Depth, method: Method, name: string): Entry => ({ kind: "request", depth, method, name });

const ACCEPTED: Entry[] = [
  { kind: "collection", depth: 0, name: "Orders", isOpen: true },
  request(1, "GET", "List orders"),
  request(1, "POST", "Create order"),
  request(1, "PUT", "Update order"),
  request(1, "DEL", "Cancel order"),
  request(1, "GET", "Receipt"),
  { kind: "folder", depth: 1, name: "Realtime", isOpen: true },
  request(2, "SSE", "Order events"),
  request(2, "WS", "Shop chat"),
  { kind: "folder", depth: 1, name: "Webhooks", isOpen: false },
  { kind: "collection", depth: 0, name: "Auth", isOpen: false },
  { kind: "flow", depth: 0, name: "Checkout to payment", isOpen: true },
  request(1, "POST", "Sign up"),
  request(1, "POST", "Create order"),
  request(1, "GET", "Get order"),
  request(1, "GET", "Receipt"),
  { kind: "flow", depth: 0, name: "Refund", isOpen: false },
];

const GROUP: Entry[] = [
  request(1, "GET", "รายการสินค้า"),
  request(1, "POST", "เพิ่มสินค้า"),
  request(1, "PUT", "แก้ราคา"),
  request(1, "DEL", "ลบสินค้า"),
  request(1, "GET", "ยอดคงเหลือ"),
];

const groupEntry = (index: number): Entry => {
  const position = index % (GROUP.length + 1);
  const group = Math.floor(index / (GROUP.length + 1)) + 1;

  return GROUP[position - 1] ?? { kind: "collection", depth: 0, name: `คลังสินค้า ${group}`, isOpen: true };
};

const SAMPLE_ROWS: SampleRow[] = [
  ...ACCEPTED,
  ...Array.from({ length: ROW_TOTAL - ACCEPTED.length }, (_, index) => groupEntry(index)),
].map((entry, index) => ({ ...entry, id: `row-${index}` }));

export { DRAFTS, SAMPLE_ROWS, SELECTED_ROW_ID };
export type { Method, SampleRow };
