import { useTasks } from "../lib/tasks";
import { usePlayer } from "../lib/player";
import { pathToPlayer } from "../lib/track";
import { albumCoverUrl, formatDuration } from "../types";
import { Cover, Spinner } from "../lib/ui";
import "../styles/download.css";

export function DownloadView() {
  const { tasks, clearDone, activeCount } = useTasks();
  const player = usePlayer();

  function playTask(id: string) {
    const t = tasks.find((x) => x.id === id);
    if (!t?.outputPath) return;
    const track = pathToPlayer(
      t.outputPath,
      t.coverPath,
      t.song.name,
      t.singerName,
      t.lyricPath,
    );
    player.play(track, [track]);
    player.setExpanded(true);
  }

  return (
    <div className="download-view">
      <div className="page-head">
        <div>
          <div className="page-title">下载队列</div>
          <div className="page-sub">
            {activeCount > 0 ? `进行中 ${activeCount} 项` : "全部完成"}
          </div>
        </div>
        {tasks.length > 0 && (
          <button className="ghost-btn" onClick={clearDone}>
            清除已完成
          </button>
        )}
      </div>

      {tasks.length === 0 ? (
        <div className="lib-empty">
          <div className="empty-icon">⬇️</div>
          <div className="lib-empty-title">暂无下载任务</div>
          <div className="lib-empty-sub">去「搜索」页点击下载，任务会出现在这里</div>
        </div>
      ) : (
        <div className="dl-list">
          {tasks.map((t) => {
            const dl = t.downloaded ?? 0;
            const total = t.total ?? 0;
            const pct =
              t.status === "done"
                ? 100
                : total > 0
                  ? Math.min(99, Math.round((dl / total) * 100))
                  : 0;
            const showBar = t.status === "downloading" || t.status === "done";
            return (
              <div className={`dl-row ${t.status}`} key={t.id}>
                <Cover
                  src={
                    t.song.cover_url ||
                    albumCoverUrl(t.song.album.mid, 300)
                  }
                  className="dl-cover"
                  rounded={11}
                />
                <div className="dl-info">
                  <div className="dl-name ellipsis">{t.song.name}</div>
                  <div className="dl-singer ellipsis">
                    {t.singerName}
                    {t.song.album.name ? ` · ${t.song.album.name}` : ""}
                  </div>
                  {showBar && (
                    <div className="dl-progress">
                      <div className="dl-progress-track">
                        <div
                          className={`dl-progress-fill ${t.status}`}
                          style={{ width: `${pct}%` }}
                        />
                      </div>
                      <span className="dl-progress-text">
                        {t.status === "done"
                          ? `${formatMB(total)} · 100%`
                          : total > 0
                            ? `${formatMB(dl)} / ${formatMB(total)} · ${pct}%`
                            : "下载中…"}
                      </span>
                    </div>
                  )}
                </div>
                <div className="dl-duration">{formatDuration(t.song.interval)}</div>
                <div className={`dl-status ${t.status}`} title={t.message}>
                  {t.status === "downloading" && <Spinner size={13} />}
                  <span className="ellipsis">{t.message}</span>
                </div>
                <button
                  className="row-btn"
                  disabled={t.status !== "done"}
                  onClick={() => playTask(t.id)}
                  title={t.status === "done" ? "播放" : "完成后可播放"}
                >
                  ▶
                </button>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

function formatMB(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 MB";
  return `${(bytes / 1048576).toFixed(1)} MB`;
}
