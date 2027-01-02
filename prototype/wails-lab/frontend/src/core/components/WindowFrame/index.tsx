import { memo } from "react";
import type { ReactNode } from "react";
import "./windowFrame.css";

const MENUS = [
  { id: "request", label: "Request" },
  { id: "flows", label: "Flows" },
  { id: "nfts", label: "NFTs" },
  { id: "load", label: "Load test" },
  { id: "history", label: "History" },
  { id: "environment", label: "Environment" },
  { id: "git", label: "Git" },
  { id: "mock", label: "Mock Server" },
  { id: "mcp", label: "MCP", waiting: 2 },
  { id: "settings", label: "ตั้งค่า" },
] as const;

type WindowFrameProps = { view: string; side: ReactNode; sideLabel: string; mainLabel: string; children: ReactNode };

const WindowFrame = memo(function WindowFrame({ view, side, sideLabel, mainLabel, children }: WindowFrameProps) {
  return (
    <div className="frame">
      <header className="top glass" aria-label="แถบหัว">
        <span className="traffic-lights" />

        <button type="button" className="pill square" aria-label="ซ่อนรายการด้านข้าง">
          <span className="ic ic-sidebar" aria-hidden="true" />
        </button>

        <button type="button" className="pill">
          <span className="ic ic-folder" aria-hidden="true" />
          <b>axum-shop</b>
          <span className="ic ic-chevron" aria-hidden="true" />
        </button>

        <span className="grow" />

        <button type="button" className="pill find">
          <span className="ic ic-search" aria-hidden="true" />
          <span>ค้นหา</span>
          <kbd>⌘K</kbd>
        </button>

        <button type="button" className="pill" aria-label="Environment ที่ใช้: dev">
          <span className="ic ic-sliders" aria-hidden="true" />
          dev
          <span className="ic ic-chevron" aria-hidden="true" />
        </button>

        <button type="button" className="pill square" aria-label="สลับธีม">
          <span className="ic ic-theme" aria-hidden="true" />
        </button>
      </header>

      <nav className="rail glass" aria-label="เมนูหลัก">
        {MENUS.map((menu) => (
          <button
            type="button"
            key={menu.id}
            className={`menu-${menu.id}`}
            aria-current={menu.id === view ? "page" : undefined}
          >
            <span className={`ic ic-${menu.id}`} aria-hidden="true" />
            <span>{menu.label}</span>
            {"waiting" in menu ? <span className="badge">{menu.waiting}</span> : null}
          </button>
        ))}
      </nav>

      <aside className="side glass" aria-label={sideLabel}>
        {side}
      </aside>

      <main className="main" aria-label={mainLabel} data-view={view}>
        {children}
      </main>

      <footer className="footer glass" aria-label="แถบล่าง">
        <button type="button">
          <span className="ic ic-branch" aria-hidden="true" />
          feat/checkout
        </button>

        <button type="button">
          <span className="ic ic-cookies" aria-hidden="true" />
          Cookies
        </button>

        <button type="button">
          <span className="ic ic-devtools" aria-hidden="true" />
          Dev Tools
        </button>

        <span className="grow" />

        <button type="button" aria-label="คีย์ลัด">
          <span className="ic ic-keyboard" aria-hidden="true" />
        </button>

        <button type="button" aria-label="เปิด Pirap บน GitHub">
          <span className="ic ic-github" aria-hidden="true" />
        </button>

        <button type="button" aria-label="Language: ไทย">
          <span className="ic ic-language" aria-hidden="true" />
          TH
          <span className="ic ic-chevron" aria-hidden="true" />
        </button>

        <button type="button" className="version">v0.2.0</button>
      </footer>
    </div>
  );
});

WindowFrame.displayName = "WindowFrame";

export { WindowFrame };
