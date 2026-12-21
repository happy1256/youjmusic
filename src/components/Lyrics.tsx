// 歌词: LRC 解析 + 同步滚动面板
import { useEffect, useMemo, useRef, useState } from "react";

export interface LyricLine {
  time: number; // 秒
  text: string;
}

/**
 * 解析 LRC。支持一行多时间戳 [00:12.34][01:20.00]歌词
 * 自动跳过 [ti:] [ar:] [al:] [by:] [offset:] 等元信息
 */
export function parseLrc(lrc: string): LyricLine[] {
  if (!lrc) return [];
  const timeRe = /\[(\d{1,2}):(\d{1,2})(?:[.:](\d{1,3}))?\]/g;
  const out: LyricLine[] = [];

  for (const raw of lrc.split(/\r?\n/)) {
    const times: number[] = [];
    let m: RegExpExecArray | null;
    timeRe.lastIndex = 0;
    while ((m = timeRe.exec(raw)) !== null) {
      const min = Number(m[1]);
      const sec = Number(m[2]);
      const fracStr = m[3] ?? "";
      const frac = fracStr ? Number(fracStr) / Math.pow(10, fracStr.length) : 0;
      times.push(min * 60 + sec + frac);
    }
    const text = raw.replace(timeRe, "").trim();
    if (!text) continue;
    // 元信息行 (无时间戳且以 [ 开头)
    if (times.length === 0) continue;
    for (const t of times) out.push({ time: t, text });
  }

  return out.sort((a, b) => a.time - b.time);
}

/** 找到当前时间对应的行号 */
export function activeLineIndex(lines: LyricLine[], t: number): number {
  let idx = -1;
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].time <= t + 0.12) idx = i;
    else break;
  }
  return idx;
}

/**
 * 歌词面板: 高亮当前行 + 自动滚动居中 + 点击跳转
 * 用户手动滚动后 4 秒内不自动跟随
 */
export function LyricsPanel({
  lines,
  currentTime,
  onSeek,
  emptyText = "暂无歌词",
}: {
  lines: LyricLine[];
  currentTime: number;
  onSeek: (t: number) => void;
  emptyText?: string;
}) {
  const listRef = useRef<HTMLDivElement | null>(null);
  const lineRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const userScrollAt = useRef(0);
  const [active, setActive] = useState(-1);

  const idx = useMemo(() => activeLineIndex(lines, currentTime), [lines, currentTime]);
  useEffect(() => {
    setActive(idx);
  }, [idx]);

  // 自动把当前行滚到中间
  useEffect(() => {
    if (idx < 0) return;
    if (Date.now() - userScrollAt.current < 4000) return;
    const box = listRef.current;
    const el = lineRefs.current[idx];
    if (!box || !el) return;
    const target = el.offsetTop - box.clientHeight / 2 + el.clientHeight / 2;
    box.scrollTo({ top: Math.max(0, target), behavior: "smooth" });
  }, [idx]);

  if (lines.length === 0) {
    return (
      <div className="lyrics-panel lyrics-empty">
        <span>{emptyText}</span>
      </div>
    );
  }

  return (
    <div
      className="lyrics-panel"
      ref={listRef}
      onWheel={() => {
        userScrollAt.current = Date.now();
      }}
      onTouchMove={() => {
        userScrollAt.current = Date.now();
      }}
    >
      <div className="lyrics-inner">
        <div className="lyrics-pad" />
        {lines.map((l, i) => (
          <button
            key={`${l.time}-${i}`}
            ref={(el) => {
              lineRefs.current[i] = el;
            }}
            className={`lyric-line ${i === active ? "active" : ""} ${
              i < active ? "passed" : ""
            }`}
            onClick={() => onSeek(l.time)}
            title="点击跳到这句"
          >
            {l.text}
          </button>
        ))}
        <div className="lyrics-pad" />
      </div>
    </div>
  );
}
