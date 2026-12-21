// 底部播放条 + 全屏播放页
import { useEffect, useState } from "react";
import { usePlayer } from "../lib/player";
import { convertFileSrc } from "@tauri-apps/api/core";

/** 本地路径 -> 可用的 CSS url (Windows 反斜杠直接塞进 url() 会导致加载失败) */
function toCssUrl(p: string): string {
  try {
    return p.startsWith("http://") ||
      p.startsWith("https://") ||
      p.startsWith("data:")
      ? p
      : convertFileSrc(p);
  } catch {
    return p;
  }
}
import { usePvCfg } from "../lib/pv";
import { PvSettings } from "./PvSettings";
import { useDragSort } from "../lib/useDragSort";
import { Cover, Modal, Spinner } from "../lib/ui";
import { readLyric } from "../lib/api";
import { formatDuration } from "../types";
import { LyricsPanel, parseLrc, type LyricLine } from "./Lyrics";
import "../styles/app.css";

const MODE_LABEL: Record<string, string> = {
  order: "顺序播放",
  shuffle: "随机播放",
  repeat: "单曲循环",
};

/** 播放模式图标 (手绘 SVG, 避免 emoji 里 🔁🔂 长得一样) */
function ModeIcon({ mode, size = 19 }: { mode: string; size?: number }) {
  const common = {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 2,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
  };

  // 顺序播放: 列表 + 向下箭头 (按列表顺序往下走)
  if (mode === "order") {
    return (
      <svg {...common}>
        <path d="M4 6h11" />
        <path d="M4 12h11" />
        <path d="M4 18h7" />
        <path d="M18 9v9" />
        <path d="m15.5 15.5 2.5 2.5 2.5-2.5" />
      </svg>
    );
  }
  // 随机播放: 交叉箭头
  if (mode === "shuffle") {
    return (
      <svg {...common}>
        <path d="M3 7h4.2c1.2 0 2.3.6 3 1.6l4.6 6.8c.7 1 1.8 1.6 3 1.6H21" />
        <path d="M3 17h4.2c1.2 0 2.3-.6 3-1.6" />
        <path d="M17 5h4v4" />
        <path d="M21 19v-4h-4" />
        <path d="m17.5 3.5 3.5 3.5-3.5 3.5" />
      </svg>
    );
  }
  // 单曲循环: 循环箭头 + 数字 1
  return (
    <svg {...common}>
      <path d="M17 2.5 20.5 6 17 9.5" />
      <path d="M3 12v-1.5A3.5 3.5 0 0 1 6.5 7H20" />
      <path d="M7 21.5 3.5 18 7 14.5" />
      <path d="M21 12v1.5A3.5 3.5 0 0 1 17.5 17H4" />
      <path d="M10.6 10.4 12.6 9.3V15.2" strokeWidth={2.6} />
    </svg>
  );
}

/** 播放队列面板: 支持拖拽排序 / 单曲移除 / 清空 */
export function QueuePanel({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const p = usePlayer();
  const drag = useDragSort(p.queue, (next) => p.syncQueue(next));

  return (
    <Modal
      open={open}
      title={`播放列表 · ${p.queue.length} 首`}
      onClose={onClose}
      width={500}
      footer={
        <>
          <span className="queue-mode-now">
            <ModeIcon mode={p.mode} size={16} />
            {MODE_LABEL[p.mode]}
          </span>
          <button className="ghost-btn" onClick={p.cycleMode}>
            切换模式
          </button>
          <button
            className="ghost-btn danger-text"
            disabled={p.queue.length === 0}
            onClick={p.clearQueue}
          >
            清空列表
          </button>
        </>
      }
    >
      {p.queue.length === 0 ? (
        <div className="add-empty">播放列表是空的</div>
      ) : (
        <>
          <div className="queue-tip">按住 ⠿ 上下拖动可调整顺序，✕ 移除单曲</div>
          <div className="queue-list" ref={drag.containerRef}>
            {p.queue.map((t, i) => (
              <div
                key={`${t.key}-${i}`}
                className={`queue-row ${i === p.index ? "current" : ""} ${
                  drag.dragIndex === i ? "dragging" : ""
                } ${drag.overIndex === i && drag.dragIndex !== i ? "drag-over" : ""}`}
                data-drag-idx={i}
                onPointerDown={(e) => drag.start(i, e)}
              >
                <span className="queue-handle" title="按住拖动排序">
                  ⠿
                </span>
                <button
                  className="queue-main"
                  onClick={() => {
                    p.jumpTo(i);
                    onClose();
                  }}
                  title="播放这首"
                >
                  <span className="queue-index">
                    {i === p.index ? (p.playing ? "▮▮" : "▶") : i + 1}
                  </span>
                  <Cover src={t.cover} className="queue-cover" rounded={8} />
                  <span className="queue-info">
                    <span className="queue-title ellipsis">{t.title}</span>
                    <span className="queue-artist ellipsis">{t.artist || "未知歌手"}</span>
                  </span>
                </button>
                <button
                  className="queue-del"
                  onClick={() => p.removeFromQueue(i)}
                  title="从列表移除"
                >
                  ✕
                </button>
              </div>
            ))}
          </div>
        </>
      )}
    </Modal>
  );
}

/** 底部常驻播放条 */
export function PlayerBar() {
  const p = usePlayer();
  const [queueOpen, setQueueOpen] = useState(false);

  // 常驻: 没在播放时显示占位条, 而不是整条消失
  if (!p.current) {
    return (
      <div className="player-bar idle">
        <div className="pb-track">
          <div className="cover-fallback pb-cover idle-cover">♪</div>
          <div className="pb-info">
            <div className="pb-title">未在播放</div>
            <div className="pb-artist">双击任意歌曲开始播放</div>
          </div>
        </div>
        <div className="pb-center">
          <div className="pb-controls">
            <button className="pb-btn" disabled>
              ⏮
            </button>
            <button className="pb-btn play" disabled>
              ▶
            </button>
            <button className="pb-btn" disabled>
              ⏭
            </button>
          </div>
          <div className="pb-progress pb-idle-track">
            <span className="pb-time">0:00</span>
            <div className="pb-idle-bar" />
            <span className="pb-time">0:00</span>
          </div>
        </div>
        <div className="pb-right">
          <button
            className="pb-icon-btn mode-btn mode"
            onClick={p.cycleMode}
            title={`播放模式：${MODE_LABEL[p.mode]}（点击切换）`}
          >
            <ModeIcon mode={p.mode} />
          </button>
          <button
            className="pb-icon-btn"
            onClick={() => setQueueOpen(true)}
            title="播放列表"
          >
            ☰
          </button>
        </div>
        <QueuePanel open={queueOpen} onClose={() => setQueueOpen(false)} />
      </div>
    );
  }

  const t = p.current;
  const disabled = p.duration <= 0;

  return (
    <>
      <div className="player-bar">
        {/* 左: 当前曲目 */}
        <div className="pb-track" onClick={() => p.setExpanded(true)} title="打开播放页">
          <Cover src={t.cover} className="pb-cover" rounded={12} />
          <div className="pb-info">
            <div className="pb-title ellipsis">
              {p.playing && <span className="pb-playing-dot" />}
              {t.title}
            </div>
            <div className="pb-artist ellipsis">{t.artist || "未知歌手"}</div>
          </div>
        </div>

        {/* 中: 控制 + 进度 */}
        <div className="pb-center">
          <div className="pb-controls">
            <button
              className="pb-btn"
              onClick={p.prev}
              disabled={p.index <= 0 && p.mode === "order"}
              title="上一首"
            >
              ⏮
            </button>
            <button className="pb-btn play" onClick={p.toggle} title="播放/暂停">
              {p.loading ? <Spinner size={16} /> : p.playing ? "⏸" : "▶"}
            </button>
            <button
              className="pb-btn"
              onClick={p.next}
              disabled={p.index >= p.queue.length - 1 && p.mode === "order"}
              title="下一首"
            >
              ⏭
            </button>
          </div>
          <div className="pb-progress">
            <span className="pb-time">{formatDuration(p.progress)}</span>
            <input
              className="slider"
              type="range"
              min={0}
              max={disabled ? 1 : p.duration}
              step={0.1}
              value={disabled ? 0 : Math.min(p.progress, p.duration)}
              style={
                {
                  "--p": `${
                    p.duration > 0
                      ? Math.min(100, (p.progress / p.duration) * 100)
                      : 0
                  }%`,
                } as React.CSSProperties
              }
              disabled={disabled}
              onChange={(e) => p.seek(Number(e.target.value))}
            />
            <span className="pb-time">{formatDuration(p.duration)}</span>
          </div>
        </div>

        {/* 右: 模式 / 列表 / 音量 / 展开 */}
        <div className="pb-right">
          <button
            className="pb-icon-btn mode"
            onClick={p.cycleMode}
            title={`${MODE_LABEL[p.mode]}（点击切换）`}
          >
            <ModeIcon mode={p.mode} />
          </button>
          <button
            className={`pb-icon-btn ${queueOpen ? "active" : ""}`}
            onClick={() => setQueueOpen(true)}
            title="播放列表"
          >
            ☰
            <span className="pb-queue-count">{p.queue.length}</span>
          </button>
          <span className="pb-vol-icon">🔊</span>
          <input
            className="slider pb-vol"
            type="range"
            min={0}
            max={1}
            step={0.01}
            value={p.volume}
            onChange={(e) => p.setVolume(Number(e.target.value))}
          />
          <button
            className="icon-btn"
            onClick={() => p.setExpanded(true)}
            title="全屏播放页"
          >
            ⤢
          </button>
        </div>
      </div>

      <QueuePanel open={queueOpen} onClose={() => setQueueOpen(false)} />
    </>
  );
}

/** 全屏播放页 */
export function PlayerView() {
  const p = usePlayer();
  const { cfg: pv } = usePvCfg();
  const [lyricLines, setLyricLines] = useState<LyricLine[]>([]);
  const [queueOpen, setQueueOpen] = useState(false);
  const lyricPath = p.current?.lyricPath;

  // 切歌时加载歌词
  useEffect(() => {
    let alive = true;
    if (!lyricPath) {
      setLyricLines([]);
      return;
    }
    readLyric(lyricPath)
      .then((txt) => {
        if (alive) setLyricLines(parseLrc(txt));
      })
      .catch(() => {
        if (alive) setLyricLines([]);
      });
    return () => {
      alive = false;
    };
  }, [lyricPath]);

  if (!p.expanded || !p.current) return null;

  const t = p.current;
  const disabled = p.duration <= 0;

  return (
    <div
      className="player-view"
      style={
        {
          "--pv-blur": `${pv.blur}px`,
          "--pv-bright": String(pv.bright / 100),
          "--pv-font": `${pv.font}px`,
          "--pv-align": pv.align,
        } as React.CSSProperties
      }
    >
      {/* 虚化封面做背景 */}
      {t.cover ? (
        <div
          className="pv-bg"
          style={{
            backgroundImage: `url("${toCssUrl(t.cover)}")`,
            filter: `blur(${pv.blur}px) saturate(1.35) brightness(${
              pv.bright / 100
            })`,
          }}
        />
      ) : (
        <div
          className="pv-bg"
          style={{
            backgroundImage: "linear-gradient(135deg,#4b3560,#2a2036)",
            filter: `blur(${pv.blur}px) saturate(1.35) brightness(${
              pv.bright / 100
            })`,
          }}
        />
      )}
      <div className="pv-bg-mask" />

      <div className="pv-content">
        <div className="pv-top">
          <span className="pv-top-label">正在播放</span>
          <button className="pv-close" onClick={() => p.setExpanded(false)} title="收起">
            ✕
          </button>
        </div>

        {/* 主体: 左侧封面+曲目信息, 右侧大歌词 */}
        <div className="pv-main">
          <div className="pv-left">
            <Cover
              src={t.cover}
              className={`pv-cover ${p.playing ? "playing" : ""}`}
              rounded={22}
            />
            <div className="pv-song">
              <h1 className="pv-title" title={t.title}>
                {t.title}
              </h1>
              <div className="pv-artist ellipsis">{t.artist || "未知歌手"}</div>
              {t.album && <div className="pv-album ellipsis">{t.album}</div>}
              <div className="pv-tags">
                <span className={`pv-chip ${p.error ? "err" : "mint"}`} title={p.error}>
                  {p.error
                    ? p.error
                    : disabled
                      ? "加载中…"
                      : formatDuration(p.duration)}
                </span>
                {t.lyricPath && <span className="pv-chip">歌词</span>}
              </div>
            </div>
          </div>

          <div className="pv-right">
            <LyricsPanel
              lines={lyricLines}
              currentTime={p.progress}
              onSeek={p.seek}
              emptyText={lyricPath ? "歌词加载中…" : "暂无歌词"}
            />
          </div>
        </div>

        {/* 底部: 居中进度条 + 控制 */}
        <div className="pv-bottom">
          <div className="pv-progress">
            <input
              className="slider pv-slider"
              style={
                {
                  "--p": `${
                    p.duration > 0
                      ? Math.min(100, (p.progress / p.duration) * 100)
                      : 0
                  }%`,
                } as React.CSSProperties
              }
              type="range"
              min={0}
              max={disabled ? 1 : p.duration}
              step={0.1}
              value={disabled ? 0 : Math.min(p.progress, p.duration)}
              disabled={disabled}
              onChange={(e) => p.seek(Number(e.target.value))}
            />
            <div className="pv-times">
              <span>{formatDuration(p.progress)}</span>
              <span>{formatDuration(p.duration)}</span>
            </div>
          </div>

          <div className="pv-controls">
            <button
              className="pv-ctrl"
              onClick={p.prev}
              disabled={p.index <= 0 && p.mode === "order"}
              title="上一首"
            >
              ⏮
            </button>
            <button className="pv-ctrl play" onClick={p.toggle} title="播放/暂停">
              {p.loading ? <Spinner size={24} /> : p.playing ? "⏸" : "▶"}
            </button>
            <button
              className="pv-ctrl"
              onClick={p.next}
              disabled={p.index >= p.queue.length - 1 && p.mode === "order"}
              title="下一首"
            >
              ⏭
            </button>
            <div className="pv-vol-inline">
              <span className="pv-vol-icon">🔊</span>
              <input
                className="slider pv-vol-slider"
                type="range"
                min={0}
                max={1}
                step={0.01}
                value={p.volume}
                onChange={(e) => p.setVolume(Number(e.target.value))}
              />
            </div>
            <div className="pv-extra">
              <PvSettings />
              <button
                className="pb-icon-btn pv-mode-btn"
                onClick={p.cycleMode}
                title={`播放模式：${MODE_LABEL[p.mode]}（点击切换，修改播放顺序）`}
              >
                <ModeIcon mode={p.mode} size={17} />
              </button>
              <button
                className={`pb-icon-btn pv-queue-btn ${queueOpen ? "active" : ""}`}
                onClick={() => setQueueOpen(true)}
                title="查看 / 编辑播放列表（拖动调整顺序）"
              >
                ☰
                <span className="pb-queue-count">{p.queue.length}</span>
              </button>
            </div>
          </div>
        </div>
      </div>

      <QueuePanel open={queueOpen} onClose={() => setQueueOpen(false)} />
    </div>
  );
}
