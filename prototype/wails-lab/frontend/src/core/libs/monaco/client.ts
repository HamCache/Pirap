import "monaco-editor/editor/contrib/suggest/browser/suggestController.js";
import { editor, Uri } from "monaco-editor/editor/editor.api.js";
import EditorWorker from "monaco-editor/editor/editor.worker.js?worker";
import { getJavaScriptWorker, javascriptDefaults, ScriptTarget } from "monaco-editor/languages/features/typescript/register.js";
import TypeScriptWorker from "monaco-editor/languages/features/typescript/ts.worker.js?worker";
import pmTypes from "./pm.d.ts.txt?raw";
import "monaco-editor/features/bracketMatching/register.js";
import "monaco-editor/features/clipboard/register.js";
import "monaco-editor/features/comment/register.js";
import "monaco-editor/features/contextmenu/register.js";
import "monaco-editor/features/find/register.js";
import "monaco-editor/features/hover/register.js";
import "monaco-editor/features/parameterHints/register.js";
import "monaco-editor/features/snippet/register.js";
import "monaco-editor/features/suggest/register.js";
import "monaco-editor/features/wordOperations/register.js";
import "monaco-editor/languages/definitions/javascript/register.js";

const THEME = "pirap";

self.MonacoEnvironment = {
  getWorker: (_workerId, label) => (label === "javascript" ? new TypeScriptWorker() : new EditorWorker()),
};

javascriptDefaults.setCompilerOptions({ target: ScriptTarget.ESNext, lib: ["es2023"], allowJs: true, allowNonTsExtensions: true });
javascriptDefaults.addExtraLib(pmTypes, "file:///pm.d.ts");

const readColors = () => {
  const probe = document.body.appendChild(document.createElement("span"));
  const read = (name: string) => {
    probe.style.color = `var(--${name})`;
    const [red = 0, green = 0, blue = 0, alpha = 1] = (getComputedStyle(probe).color.match(/[\d.]+/g) ?? []).map(Number);
    const hex = [red, green, blue, alpha * 255].map((channel) => Math.round(channel).toString(16).padStart(2, "0"));

    return { hex: `#${hex.join("")}`, isDark: red + green + blue < 384 };
  };
  const colors = {
    isDark: read("panel").isDark,
    ink: read("ink").hex,
    muted: read("muted").hex,
    line: read("line").hex,
    panel: read("panel").hex,
    sunk: read("sunk").hex,
    accent: read("accent").hex,
    tint: read("tint").hex,
    violet: read("violet").hex,
    amber: read("amber").hex,
    green: read("green").hex,
  };
  probe.remove();

  return colors;
};

const applyTheme = () => {
  const colors = readColors();

  editor.defineTheme(THEME, {
    base: colors.isDark ? "vs-dark" : "vs",
    inherit: true,
    rules: [
      { token: "", foreground: colors.ink },
      { token: "comment", foreground: colors.muted },
      { token: "keyword", foreground: colors.violet },
      { token: "string", foreground: colors.green },
      { token: "number", foreground: colors.amber },
    ],
    colors: {
      "editor.background": colors.panel,
      "editor.foreground": colors.ink,
      "editor.lineHighlightBackground": colors.sunk,
      "editor.selectionBackground": colors.tint,
      "editorCursor.foreground": colors.accent,
      "editorLineNumber.foreground": colors.muted,
      "editorWidget.background": colors.sunk,
      "editorWidget.border": colors.line,
      "editorSuggestWidget.background": colors.sunk,
      "editorSuggestWidget.border": colors.line,
      "editorSuggestWidget.foreground": colors.ink,
      "editorSuggestWidget.selectedBackground": colors.tint,
      "editorSuggestWidget.selectedForeground": colors.ink,
      "editorSuggestWidget.highlightForeground": colors.accent,
      "editorSuggestWidget.focusHighlightForeground": colors.accent,
    },
  });
  editor.setTheme(THEME);
};

// Monaco rejects until its language mode has loaded, and announces no event for that.
const connectWorker = async (uri: Uri, attempts = 400): Promise<void> => {
  try {
    const connect = await getJavaScriptWorker();
    await connect(uri);
  } catch (error) {
    if (attempts === 0) throw error;
    await new Promise((resolve) => setTimeout(resolve, 25));
    await connectWorker(uri, attempts - 1);
  }
};

const createScriptEditor = (host: HTMLElement) => {
  applyTheme();
  const scheme = window.matchMedia("(prefers-color-scheme: dark)");
  scheme.addEventListener("change", applyTheme);

  const model = editor.createModel("", "javascript", Uri.parse("file:///script.js"));
  const instance = editor.create(host, {
    model,
    theme: THEME,
    ariaLabel: "Script",
    automaticLayout: true,
    disableLayerHinting: true,
    overviewRulerLanes: 0,
    overviewRulerBorder: false,
    hideCursorInOverviewRuler: true,
    fontFamily: getComputedStyle(document.documentElement).getPropertyValue("--mono"),
    fontSize: 13,
    minimap: { enabled: false },
    scrollBeyondLastLine: false,
  });
  instance.focus();
  model.onDidChangeContent(() => {
    host.dataset.value = model.getValue();
  });

  void connectWorker(model.uri)
    .then(() => {
      host.dataset.readyMs = String(Math.round(performance.now()));
    })
    .catch((error: unknown) => {
      if (!model.isDisposed()) reportError(error);
    });

  return () => {
    scheme.removeEventListener("change", applyTheme);
    instance.dispose();
    model.dispose();
  };
};

export { createScriptEditor };
