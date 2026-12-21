import { useEffect, useMemo, useRef, useState } from "react";
import { useSearch, type SearchCred } from "../lib/search";
import { useTasks } from "../lib/tasks";
import { useSettings } from "../lib/settings";
import { usePlayer } from "../lib/player";
import { pathToPlayer } from "../lib/track";
import {
  QUALITY_OPTIONS,
  NETEASE_QUALITY_OPTIONS,
  qualityOf,
  neQualityOf,
} from "../lib/quality";
import {
  albumCoverUrl,
  formatDuration,
  formatSize,
  type NeLogin,
  type Song,
  type Source,
} from "../types";
import { Cover, LoadingBlock } from "../lib/ui";
import {
  clearSearchHistory,
  getSearchHistory,
  pushSearch,
} from "../lib/history";
import "../styles/search.css";

interface Props {
  authst: string;
  uin: string;
  ne: NeLogin | null;
}

const SEARCH_TYPES = [
  { value: 0, label: "单曲" },
  { value: 1, label: "歌手" },
  { value: 2, label: "专辑" },
  { value: 3, label: "歌单" },
];

const SRC_KEY = "youzi.source";

export function SearchView({ authst, uin, ne }: Props) {
  const s = useSearch();
  const { tasks, startDownload } = useTasks();
  const { settings, update } = useSettings();
  const player = usePlayer();
  const [tip, setTip] = useState("");
  const [history, setHistory] = useState<string[]>(() => getSearchHistory());

  const qqReady = !!authst;
  const neReady = !!ne?.found;

  // 默认源: 有登录态的; 两个都有则用上次选择
  const [source, setSource] = useState<Source>(() => {
    let saved: string | null = null;
    try {
      saved = localStorage.getItem(SRC_KEY);
    } catch {
      /* ignore */
    }
    if (saved === "netease" && neReady) return "netease";
    if (saved === "qq" && qqReady) return "qq";
    return qqReady ? "qq" : "netease";
  });

  useEffect(() => {
    try {
      localStorage.setItem(SRC_KEY, source);
    } catch {
      /* ignore */
    }
  }, [source]);

  // 切换音源后自动用当前关键词重新搜索 (避免切过去一片空白)
  const prevSource = useRef<Source | null>(null);
  useEffect(() => {
    const prev = prevSource.current;
    prevSource.current = source;
    if (prev !== null && prev !== source && s.query.trim()) {
      const ok = source === "netease" ? neReady : qqReady;
      if (ok) {
        void s.doSearch(
          { source, authst, uin, musicU: ne?.music_u ?? "" },
          1,
        );
      } else {
        s.clear();
        setTip(
          source === "netease"
            ? "网易云音乐未检测到登录态，请先点侧边栏卡片检测"
            : "QQ 音乐未检测到登录态，请先点侧边栏卡片检测",
        );
      }
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source]);

  const isNe = source === "netease";
  const ready = isNe ? neReady : qqReady;
  const quality = isNe ? settings.netease_quality : settings.quality;
  const qualityOpts = isNe ? NETEASE_QUALITY_OPTIONS : QUALITY_OPTIONS;
  const badgeOf = isNe ? neQualityOf(quality).badge : qualityOf(quality).badge;

  const qqAuth = useMemo(() => ({ authst, uin }), [authst, uin]);

  function cred(): SearchCred {
    return {
      source,
      authst: qqAuth.authst,
      uin: qqAuth.uin,
      musicU: ne?.music_u ?? "",
    };
  }

  function runSearch(page = 1) {
    if (!ready) {
      setTip(
        isNe
          ? "还没检测到网易云音乐登录态：打开客户端并登录后，点侧边栏「网易云音乐」卡片检测"
          : "还没检测到 QQ 音乐登录态：打开客户端并登录后，点侧边栏「QQ 音乐」卡片检测",
      );
      return;
    }
    pushSearch(s.query);
    setHistory(getSearchHistory());
    void s.doSearch(cred(), page);
  }

  function singerOf(song: Song): string {
    return song.singer.map((x) => x.name).join("、") || "未知歌手";
  }

  function coverOf(song: Song): string {
    if (song.source === "netease" && song.cover_url) return song.cover_url;
    return albumCoverUrl(song.album.mid, 300);
  }

  // 网易云各档码率 (bps), 用于按曲长估算大小
  const NE_BR: Record<number, number> = {
    0: 128000,
    1: 320000,
    2: 955304,
    3: 1724414,
    4: 2938050,
  };

  /** 按所选音质取预估大小 (网易云搜索不返回 size, 用码率×时长估算) */
  function sizeOf(song: Song): number {
    if (song.source === "netease") {
      const br = NE_BR[settings.netease_quality] ?? 320000;
      return Math.round((br * song.interval) / 8);
    }
    if (quality === 0) return song.file.size_flac;
    if (quality === 1) return song.file.size_320mp3 || song.file.size_192ogg;
    return song.file.size_192ogg || song.file.size_128mp3;
  }

  function taskOf(song: Song) {
    return tasks.find((t) => t.song.mid === song.mid && t.song.source === song.source);
  }

  function playSong(song: Song) {
    const done = taskOf(song);
    if (done?.status === "done" && done.outputPath) {
      const t = pathToPlayer(
        done.outputPath,
        done.coverPath,
        song.name,
        singerOf(song),
        done.lyricPath,
      );
      player.play(t, [t]);
      player.setExpanded(true);
      return;
    }
    if (done?.status === "downloading" || done?.status === "queued") {
      setTip(`「${song.name}」正在下载，完成后会自动播放`);
      return;
    }
    setTip(`正在下载「${song.name}」，完成后自动播放…`);
    startDownload({
      song,
      singerName: singerOf(song),
      outputDir: settings.output_dir,
      saveCover: settings.save_cover,
      authst,
      uin,
      quality: settings.quality,
      musicU: ne?.music_u,
      neteaseQuality: settings.netease_quality,
      onDone: (r) => {
        setTip("");
        const t = pathToPlayer(
          r.output_path,
          r.cover_path,
          song.name,
          singerOf(song),
          r.lyric_path,
        );
        player.play(t, [t]);
        player.setExpanded(true);
      },
    });
  }

  function downloadSong(song: Song) {
    startDownload({
      song,
      singerName: singerOf(song),
      outputDir: settings.output_dir,
      saveCover: settings.save_cover,
      authst,
      uin,
      quality: settings.quality,
      musicU: ne?.music_u,
      neteaseQuality: settings.netease_quality,
    });
  }

  return (
    <div className="search-view">
      <div className="search-hero">
        <h1 className="search-brand">柚见音乐</h1>

        {/* 音源切换 */}
        <div className="src-switch">
          <button
            className={`src-btn ${source === "qq" ? "active" : ""} ${qqReady ? "" : "off"}`}
            onClick={() => {
              setSource("qq");
              s.setSearchType(0);
            }}
            title={qqReady ? "QQ 音乐" : "QQ 音乐未登录"}
          >
            <span className="src-dot qq" />
            QQ音乐
            {!qqReady && <span className="src-off">未登录</span>}
          </button>
          <button
            className={`src-btn ${source === "netease" ? "active" : ""} ${neReady ? "" : "off"}`}
            onClick={() => {
              setSource("netease");
              s.setSearchType(0);
            }}
            title={neReady ? "网易云音乐" : "网易云音乐未登录"}
          >
            <span className="src-dot ne" />
            网易云音乐
            {!neReady && <span className="src-off">未登录</span>}
          </button>
        </div>

        <div className="search-bar">
          <span className="search-icon">🔍</span>
          <input
            className="search-input"
            placeholder={
              isNe ? "在网易云音乐搜索歌曲…" : "在 QQ 音乐搜索歌曲、歌手、专辑…"
            }
            value={s.query}
            onChange={(e) => s.setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") runSearch();
            }}
          />
          <button
            className="search-go"
            onClick={() => runSearch()}
            disabled={s.loading || !s.query.trim()}
          >
            {s.loading ? "搜索中" : "搜索"}
          </button>
        </div>

        <div className="search-filters">
          {!isNe &&
            SEARCH_TYPES.map((t) => (
              <button
                key={t.value}
                className={`filter-chip ${s.searchType === t.value ? "active" : ""}`}
                onClick={() => s.setSearchType(t.value)}
              >
                {t.label}
              </button>
            ))}
          {isNe && <span className="filter-note">网易云音乐按单曲搜索</span>}
          <span className="filter-divider" />
          <select
            className="select-pill"
            value={quality}
            onChange={(e) =>
              void update(
                isNe
                  ? { netease_quality: Number(e.target.value) }
                  : { quality: Number(e.target.value) },
              )
            }
            title="下载音质"
          >
            {qualityOpts.map((q) => (
              <option key={q.value} value={q.value}>
                {q.label}
              </option>
            ))}
          </select>
        </div>
      </div>

      {!s.query.trim() && history.length > 0 && (
        <div className="search-history">
          <span className="sh-label">最近搜索</span>
          {history.map((w) => (
            <button
              key={w}
              className="sh-chip"
              onClick={() => {
                s.setQuery(w);
                pushSearch(w);
                setHistory(getSearchHistory());
                // 带上关键词, 立即用当前音源搜索
                void s.doSearch(
                  { source, authst, uin, musicU: ne?.music_u ?? "" },
                  1,
                  w,
                );
              }}
              title={`搜索「${w}」`}
            >
              {w}
            </button>
          ))}
          <button
            className="sh-clear"
            onClick={() => {
              clearSearchHistory();
              setHistory([]);
            }}
          >
            清空
          </button>
        </div>
      )}

      {tip && <div className="search-tip">{tip}</div>}
      {s.error && <div className="search-error">{s.error}</div>}
      {s.sum > 0 && (
        <div className="result-meta">
          找到 <b>{s.sum}</b> 条结果
          <span className="result-meta-sub">
            · 来自{s.resultSource === "netease" ? "网易云音乐" : "QQ 音乐"} ·
            点封面播放会自动下载并打开播放页
          </span>
        </div>
      )}

      {s.loading && s.results.length === 0 ? (
        <LoadingBlock text="正在搜索…" />
      ) : (
        <div className="song-list">
          {s.results.map((song, idx) => {
            const tk = taskOf(song);
            const downloading = tk?.status === "downloading" || tk?.status === "queued";
            const done = tk?.status === "done";
            const failed = tk?.status === "error";
            const size = sizeOf(song);
            return (
              <div className="song-row" key={`${song.source}-${song.mid}-${idx}`}>
                <button
                  className="song-cover-wrap"
                  onClick={() => playSong(song)}
                  title="播放（未下载则先下载）"
                >
                  <Cover src={coverOf(song)} className="song-cover" rounded={11} />
                  <span className="song-play-mask">{downloading ? "…" : "▶"}</span>
                </button>

                <div className="song-info">
                  <div className="song-name ellipsis">
                    <span className={`src-tag ${song.source === "netease" ? "ne" : "qq"}`}>
                      {song.source === "netease" ? "网易" : "QQ"}
                    </span>
                    {song.name}
                    {song.subtitle && (
                      <span className="song-subtitle">（{song.subtitle}）</span>
                    )}
                  </div>
                  <div className="song-singer ellipsis">
                    {song.singer.map((x) => x.name).join(" / ")}
                    {song.album.name && (
                      <span className="song-album"> · {song.album.name}</span>
                    )}
                  </div>
                </div>

                <div className="song-quality">
                  <span
                    className={`quality-badge ${
                      isNe ? "ne" : quality === 0 ? "flac" : "ogg"
                    }`}
                  >
                    {badgeOf}
                  </span>
                </div>

                <div className="song-duration">{formatDuration(song.interval)}</div>

                <div
                  className="song-size"
                  title={song.source === "netease" ? "按码率与时长估算" : "实际大小"}
                >
                  {size > 0
                    ? `${song.source === "netease" ? "~" : ""}${formatSize(size)}`
                    : "—"}
                </div>

                <div className="song-actions">
                  {downloading && <span className="row-state">下载中…</span>}
                  {done && <span className="row-state ok">已下载</span>}
                  {failed && (
                    <span className="row-state err" title={tk?.message}>
                      失败
                    </span>
                  )}
                  <button
                    className="row-btn"
                    onClick={() => downloadSong(song)}
                    disabled={downloading || done}
                    title="下载到本地"
                  >
                    ⬇
                  </button>
                </div>
              </div>
            );
          })}

          {!s.loading && s.results.length === 0 && (
            <div className="search-empty">
              <div className="search-empty-icon">🍊</div>
              <div className="search-empty-title">
                {s.searched ? "没有找到相关歌曲" : "输入关键词开始搜索"}
              </div>
              <div className="search-empty-sub">
                {s.searched
                  ? `已按「${s.query}」在${isNe ? "网易云音乐" : "QQ 音乐"}（单曲）搜索，但没有结果。可换关键词，或稍后重试（接口可能限流）`
                  : `当前音源：${isNe ? "网易云音乐" : "QQ 音乐"}（点上方可切换）`}
              </div>
              {s.searched && (
                <button className="ghost-btn" onClick={() => runSearch()}>
                  重新搜索
                </button>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
