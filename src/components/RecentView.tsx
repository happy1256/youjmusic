// 最近播放: 本地记录 (播放时写入), 点击续播并自动带进度
import { useState } from "react";
import {
  clearRecent,
  getRecent,
  recentToTrack,
} from "../lib/history";
import { usePlayer } from "../lib/player";
import { Cover } from "../lib/ui";
import "../styles/library.css";

export function RecentView() {
  const p = usePlayer();
  const [list, setList] = useState(getRecent);
  const tracks = list.map(recentToTrack);

  function playAt(i: number) {
    p.play(tracks[i], tracks);
    p.setExpanded(true);
  }

  function when(at: number): string {
    const d = Date.now() - at;
    const min = Math.floor(d / 60000);
    if (min < 1) return "刚刚";
    if (min < 60) return `${min} 分钟前`;
    const h = Math.floor(min / 60);
    if (h < 24) return `${h} 小时前`;
    const day = Math.floor(h / 24);
    if (day < 30) return `${day} 天前`;
    return new Date(at).toLocaleDateString();
  }

  return (
    <div className="library-view">
      <div className="page-head">
        <div>
          <div className="page-title">最近播放</div>
          <div className="page-sub">
            最近听过的 {list.length} 首 · 点任意一首从上次位置继续
          </div>
        </div>
        {list.length > 0 && (
          <button
            className="ghost-btn"
            onClick={() => {
              clearRecent();
              setList([]);
            }}
          >
            清空记录
          </button>
        )}
      </div>

      {list.length === 0 ? (
        <div className="lib-empty">
          <div className="empty-icon">🕘</div>
          <div className="lib-empty-title">还没有播放记录</div>
          <div className="lib-empty-sub">播放任意一首歌，这里就会记下来</div>
        </div>
      ) : (
        <div className="recent-list">
          {list.map((r, i) => {
            const cur = p.current?.key === r.key;
            return (
              <div
                className={`recent-row ${cur ? "current" : ""}`}
                key={r.key}
                onClick={() => playAt(i)}
                title="点击播放（从上次位置继续）"
              >
                <span className="recent-index">
                  {cur ? (p.playing ? "▮▮" : "▶") : i + 1}
                </span>
                <Cover src={r.cover} className="recent-cover" rounded={9} />
                <div className="recent-info">
                  <div className="recent-title ellipsis">{r.title}</div>
                  <div className="recent-artist ellipsis">
                    {r.artist || "未知歌手"}
                  </div>
                </div>
                <span className="recent-when">{when(r.at)}</span>
                <button className="row-btn" title="播放">
                  ▶
                </button>
              </div>
            );
          })}
        </div>
      )}

      {list.length > 0 && (
        <div className="recent-foot">
          只记录本地已下载的歌曲 · 进度在每 3 秒自动保存 · 最多保留 60 条
        </div>
      )}
    </div>
  );
}
