// 播放页显示设置: 按钮放播放条音量旁, 面板从底部浮出
import { useEffect, useRef, useState } from "react";
import { PV_DEFAULTS, usePvCfg } from "../lib/pv";

export function PvSettings() {
  const { cfg, patch, reset } = usePvCfg();
  const [open, setOpen] = useState(false);
  const boxRef = useRef<HTMLDivElement | null>(null);

  // 点外部关闭
  useEffect(() => {
    if (!open) return;
    const h = (e: MouseEvent) => {
      if (boxRef.current && !boxRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", h);
    return () => window.removeEventListener("mousedown", h);
  }, [open]);

  return (
    <div className="pv-set" ref={boxRef}>
      <button
        className={`pb-icon-btn pv-set-btn ${open ? "active" : ""}`}
        onClick={() => setOpen((v) => !v)}
        title="播放页显示设置（背景虚化/亮度/歌词字号/对齐）"
      >
        ⚙
      </button>

      {open && (
        <div className="pv-set-pop">
          <div className="pv-set-head">
            <span>播放页显示</span>
            <button className="icon-btn" onClick={() => setOpen(false)} title="关闭">
              ✕
            </button>
          </div>

          <label className="pv-set-row">
            <span>背景虚化</span>
            <input
              className="slider"
              type="range"
              min={0}
              max={90}
              step={1}
              value={cfg.blur}
              onChange={(e) => patch({ blur: Number(e.target.value) })}
            />
            <b>{cfg.blur}</b>
          </label>

          <label className="pv-set-row">
            <span>背景亮度</span>
            <input
              className="slider"
              type="range"
              min={25}
              max={100}
              step={1}
              value={cfg.bright}
              onChange={(e) => patch({ bright: Number(e.target.value) })}
            />
            <b>{cfg.bright}%</b>
          </label>

          <label className="pv-set-row">
            <span>歌词字号</span>
            <input
              className="slider"
              type="range"
              min={16}
              max={36}
              step={1}
              value={cfg.font}
              onChange={(e) => patch({ font: Number(e.target.value) })}
            />
            <b>{cfg.font}</b>
          </label>

          <div className="pv-set-row">
            <span>歌词对齐</span>
            <div className="pv-set-seg">
              <button
                className={cfg.align === "center" ? "active" : ""}
                onClick={() => patch({ align: "center" })}
              >
                居中
              </button>
              <button
                className={cfg.align === "left" ? "active" : ""}
                onClick={() => patch({ align: "left" })}
              >
                左对齐
              </button>
            </div>
          </div>

          <button className="ghost-btn pv-set-reset" onClick={reset}>
            恢复默认（虚化 {PV_DEFAULTS.blur} · 亮度 {PV_DEFAULTS.bright}% · 字号 {PV_DEFAULTS.font}）
          </button>
        </div>
      )}
    </div>
  );
}
