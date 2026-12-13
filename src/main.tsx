import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { isDesktop } from "./lib/api";
import "./styles.css";

// This is an app window, not a web page: no browser menu with "Reload", and no
// reload shortcuts. Text fields keep their menu so copy and paste still work.
if (isDesktop) {
  window.addEventListener("contextmenu", (e) => {
    const el = e.target as HTMLElement | null;
    if (!el?.closest("input, textarea")) e.preventDefault();
  });
  window.addEventListener("keydown", (e) => {
    const reload = e.key === "F5" || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "r");
    if (reload) e.preventDefault();
  });
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
