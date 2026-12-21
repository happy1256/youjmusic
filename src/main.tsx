import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles/global.css";

// 全局错误捕获，白屏时能直接看到错误
window.addEventListener("error", (e) => {
  const el = document.createElement("pre");
  el.style.cssText =
    "position:fixed;top:0;left:0;right:0;z-index:99999;background:#a33;color:#fff;padding:16px;font-size:13px;white-space:pre-wrap;";
  el.textContent = "JS ERROR: " + (e.message || e.error || "unknown");
  document.body.appendChild(el);
});

window.addEventListener("unhandledrejection", (e) => {
  const el = document.createElement("pre");
  el.style.cssText =
    "position:fixed;top:0;left:0;right:0;z-index:99999;background:#a33;color:#fff;padding:16px;font-size:13px;white-space:pre-wrap;";
  el.textContent = "PROMISE ERROR: " + String(e.reason);
  document.body.appendChild(el);
});

const root = document.getElementById("root");
if (!root) {
  document.body.innerHTML = "<h1 style='color:red'>找不到 #root 元素</h1>";
} else {
  ReactDOM.createRoot(root).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}
