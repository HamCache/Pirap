import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { readTheme } from "@lab/core/libs/readTheme";
import { readView } from "@lab/core/libs/readView";
import { Lab } from "@lab/features/lab/Lab";
import "./theme.css";

const theme = readTheme(window.location.search);
if (theme) document.documentElement.dataset.theme = theme;

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no #root element");

createRoot(root).render(
  <StrictMode>
    <Lab view={readView(window.location.search)} />
  </StrictMode>,
);
