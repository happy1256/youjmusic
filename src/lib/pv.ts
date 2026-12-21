// 播放页个性化设置 (独立 localStorage, 与全局主题/背景设置无关)
import { useEffect, useState } from "react";
const KEY = "youzi.pv.cfg";

export interface PvCfg {
  /** 背景虚化程度 px (0-90) */
  blur: number;
  /** 背景亮度 % (25-100) */
  bright: number;
  /** 歌词字号 px (16-36) */
  font: number;
  /** 歌词对齐 */
  align: "center" | "left";
}

export const PV_DEFAULTS: PvCfg = {
  blur: 30,
  bright: 100,
  font: 22,
  align: "center",
};

export function loadPvCfg(): PvCfg {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return { ...PV_DEFAULTS };
    const v = JSON.parse(raw) as Partial<PvCfg>;
    return {
      blur: clamp(v.blur ?? PV_DEFAULTS.blur, 0, 90),
      bright: clamp(v.bright ?? PV_DEFAULTS.bright, 25, 100),
      font: clamp(v.font ?? PV_DEFAULTS.font, 16, 36),
      align: v.align === "left" ? "left" : "center",
    };
  } catch {
    return { ...PV_DEFAULTS };
  }
}

export function savePvCfg(c: PvCfg) {
  try {
    localStorage.setItem(KEY, JSON.stringify(c));
  } catch {
    /* ignore */
  }
}

function clamp(v: number, min: number, max: number) {
  return Math.max(min, Math.min(max, Number.isFinite(v) ? v : min));
}


const EVT = "pv-cfg-change";

/** 共享播放页配置: 面板改完 -> 广播 -> 播放页即时跟随 */
export function usePvCfg() {
  const [cfg, setCfg] = useState<PvCfg>(loadPvCfg);

  useEffect(() => {
    const h = () => setCfg(loadPvCfg());
    window.addEventListener(EVT, h);
    return () => window.removeEventListener(EVT, h);
  }, []);

  function patch(p: Partial<PvCfg>) {
    const next: PvCfg = { ...loadPvCfg(), ...p };
    savePvCfg(next);
    window.dispatchEvent(new Event(EVT));
  }

  function reset() {
    savePvCfg({ ...PV_DEFAULTS });
    window.dispatchEvent(new Event(EVT));
  }

  return { cfg, patch, reset };
}
