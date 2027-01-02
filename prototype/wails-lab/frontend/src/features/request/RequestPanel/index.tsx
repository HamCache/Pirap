import { memo } from "react";
import chevron from "./icons/chevron.svg";
import check from "./icons/check.svg";
import plus from "./icons/plus.svg";
import send from "./icons/send.svg";

const mask = (url: string) => ({ maskImage: `url("${url}")` });

const CHEVRON = mask(chevron);
const CHECK = mask(check);
const PLUS = mask(plus);
const SEND = mask(send);

const OPEN_TABS = [
  { method: "POST", name: "Create order", isDraft: true, isActive: true, isPeek: false },
  { method: "WS", name: "Shop chat", isDraft: false, isActive: false, isPeek: false },
  { method: "GET", name: "Request ใหม่", isDraft: true, isActive: false, isPeek: false },
  { method: "GET", name: "List orders", isDraft: false, isActive: false, isPeek: true },
] as const;

const REQUEST_TABS = [
  { name: "Params", count: "1", isSet: false },
  { name: "Auth", count: "", isSet: true },
  { name: "Headers", count: "1", isSet: false },
  { name: "Body", count: "", isSet: true },
  { name: "Script", count: "", isSet: false },
  { name: "Settings", count: "", isSet: false },
  { name: "Docs", count: "", isSet: true },
] as const;

const RESPONSE_TABS = ["Body", "Headers", "Cookies", "Tests 1/1", "Visualize"] as const;

type Tone = "plain" | "word" | "call" | "text" | "number";

type Line = { number: number; parts: [Tone, string][] };

const toLines = (parts: [Tone, string][][]): Line[] => parts.map((line, index) => ({ number: index + 1, parts: line }));

const SCRIPT = toLines([
  [["word", "const"], ["plain", " order = pm.response."], ["call", "json"], ["plain", "();"]],
  [],
  [["plain", "pm."], ["call", "test"], ["plain", "("], ["text", '"order created"'], ["plain", ", () => {"]],
  [["plain", "  pm."], ["call", "expect"], ["plain", "(pm.response.code).to."], ["call", "equal"], ["plain", "("], ["number", "201"], ["plain", ");"]],
  [["plain", "});"]],
  [["plain", "pm.environment."], ["call", "set"], ["plain", "("], ["text", '"order_id"'], ["plain", ", order.id);"]],
  [["plain", "pm.res"]],
]);

const ANSWER = toLines([
  [["plain", "{"]],
  [["word", '  "id"'], ["plain", ": "], ["number", "1042"], ["plain", ","]],
  [["word", '  "status"'], ["plain", ": "], ["text", '"pending"'], ["plain", ","]],
  [["word", '  "total"'], ["plain", ": "], ["number", "59000"], ["plain", ","]],
  [["word", '  "items"'], ["plain", ": ["]],
  [["plain", "    { "], ["word", '"sku"'], ["plain", ": "], ["text", '"SEED-1KG"'], ["plain", ", "], ["word", '"qty"'], ["plain", ": "], ["number", "2"], ["plain", " }"]],
  [["plain", "  ],"]],
  [["word", '  "created_at"'], ["plain", ": "], ["text", '"2026-12-30T09:14:02Z"']],
  [["plain", "}"]],
]);

const codeLines = (lines: Line[]) =>
  lines.map((line) => (
    <div key={line.number}>
      <i>{line.number}</i>

      {line.parts.map(([tone, text], index) => (
        <span key={index} className={`tone-${tone}`}>
          {text}
        </span>
      ))}
    </div>
  ));

const RequestPanel = memo(function RequestPanel() {
  return (
    <>
      <div className="strip">
        {OPEN_TABS.map((tab) => (
          <button
            type="button"
            key={tab.name}
            className={tab.isPeek ? "tab peek" : "tab"}
            aria-current={tab.isActive ? "page" : undefined}
          >
            <span className={`method ${tab.method}`}>{tab.method}</span>
            <span className="name-text">{tab.name}</span>
            {tab.isDraft ? <span className="dot" role="img" aria-label="ยังไม่บันทึก" /> : null}
          </button>
        ))}

        <button type="button" className="icon-button" aria-label="เปิด tab ใหม่">
          <span className="ic" style={PLUS} aria-hidden="true" />
        </button>

        <button type="button" className="icon-button all-tabs" aria-label="tab ทั้งหมด">
          <span className="ic" style={CHEVRON} aria-hidden="true" />
        </button>
      </div>

      <div className="title-row">
        <h1>Create order</h1>
        <span className="crumb">Orders</span>

        <span className="chip">
          <span className="dot" />
          ร่าง แก้ 2 จุด
        </span>

        <span className="grow" />
        <button type="button" className="btn">ดูความต่าง</button>
        <button type="button" className="btn">คืนค่าเดิม</button>
        <button type="button" className="btn save">บันทึก</button>
      </div>

      <div className="address">
        <button type="button" className="verb POST" aria-label="Method: POST">
          <span className="method">POST</span>
          <span className="ic" style={CHEVRON} aria-hidden="true" />
        </button>

        <code>
          <span className="variable">{"{{base_url}}"}</span>/orders
        </code>

        <button type="button" className="btn send">
          <span className="ic" style={SEND} aria-hidden="true" />
          ส่ง
        </button>
      </div>

      <div className="split">
        <section className="compose" aria-label="Request">
          <div className="tabs">
            {REQUEST_TABS.map((tab) => (
              <button type="button" key={tab.name} aria-current={tab.name === "Script" ? "true" : undefined}>
                {tab.name}
                {tab.count ? <span className="count">{tab.count}</span> : null}
                {tab.isSet ? <span className="set-dot" /> : null}
              </button>
            ))}
          </div>

          <div className="sub">
            <button type="button">Pre-request</button>
            <button type="button" aria-pressed="true">Post-response</button>
            <span className="grow" />

            <button type="button" className="snippet">
              แทรก snippet
              <span className="ic" style={CHEVRON} aria-hidden="true" />
            </button>
          </div>

          <div className="run-note">
            <span>รันตามลำดับ: Orders แล้ว request นี้</span>
            <span className="grow" />
            <span>รัน script</span>
            <button type="button" className="switch" role="switch" aria-checked="true" aria-label="รัน script" />
          </div>

          <div className="editor">
            <div className="code">{codeLines(SCRIPT)}</div>
          </div>
        </section>

        <section className="answer" aria-label="คำตอบ">
          <div className="status">
            <b>201 Created</b>
            <span>84 ms</span>
            <span>312 B</span>
          </div>

          <div className="tabs">
            {RESPONSE_TABS.map((name) => (
              <button type="button" key={name} aria-current={name === "Body" ? "true" : undefined}>
                {name}
              </button>
            ))}
          </div>

          <div className="json">
            <div className="code">{codeLines(ANSWER)}</div>
          </div>

          <p className="test-result">
            <span className="ic" style={CHECK} aria-hidden="true" />
            order created
          </p>
        </section>
      </div>
    </>
  );
});

RequestPanel.displayName = "RequestPanel";

export { RequestPanel };
