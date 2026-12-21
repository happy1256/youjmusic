import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  createPlaylist,
  deletePlaylist,
  markPlaylistTrackDownloaded,
  listPlaylistTracks,
  listPlaylists,
  removeTrackFromPlaylist,
  renamePlaylist,
  reorderPlaylistTracks,
  reorderPlaylists,
  setPlaylistCover,
} from "../lib/api";
import { useSettings } from "../lib/settings";
import { useTasks } from "../lib/tasks";
import {
  QUALITY_OPTIONS,
  NETEASE_QUALITY_OPTIONS,
  qualityLabel,
  qualityOf,
} from "../lib/quality";
import { ImportQqModal } from "./ImportQqModal";
import { usePlayer } from "../lib/player";
import { pathToPlayer } from "../lib/track";
import type { Song } from "../types";
import { useDragSort } from "../lib/useDragSort";
import type { Playlist, PlaylistTrack } from "../types";
import { Cover, LoadingBlock, Modal, Spinner, SrcTag, friendlyError } from "../lib/ui";
import { formatSize } from "../types";
import { AddSongsModal } from "./AddSongsModal";
import { AddToPlaylistModal, type AddTarget } from "./AddToPlaylist";
import "../styles/playlist.css";

export function PlaylistView({
  authst,
  uin,
  ne,
}: {
  authst: string;
  uin: string;
  ne?: import("../types").NeLogin | null;
}) {
  const player = usePlayer();
  const { settings } = useSettings();
  const { startDownload } = useTasks();
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [selected, setSelected] = useState<Playlist | null>(null);
  const [tracks, setTracks] = useState<PlaylistTrack[]>([]);
  const [tracksLoading, setTracksLoading] = useState(false);

  const [nameModal, setNameModal] = useState(false);
  const [nameInput, setNameInput] = useState("");
  /** 改名: 目标歌单 + 输入框 (null=关闭) */
  const [renameTarget, setRenameTarget] = useState<Playlist | null>(null);
  const [renameInput, setRenameInput] = useState("");
  const [confirmDel, setConfirmDel] = useState<Playlist | null>(null);
  const [coverModal, setCoverModal] = useState(false);
  const [addModal, setAddModal] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  // 批量下载进度
  const [dl, setDl] = useState<{ index: number; total: number; title: string } | null>(null);
  const [dlMsg, setDlMsg] = useState("");
  /** 批量下载前的音质选择 (null=关闭) */
  const [qPick, setQPick] = useState<number | null>(null);
  /** 单曲下载: 待选音质的曲目 (面板渲染在该行内, 贴着按钮) */
  const [onePick, setOnePick] = useState<PlaylistTrack | null>(null);
  const [addOther, setAddOther] = useState<AddTarget | null>(null);

  async function loadPlaylists() {
    setLoading(true);
    try {
      setPlaylists(await listPlaylists());
      setError("");
    } catch (e) {
      setError(friendlyError(e));
    } finally {
      setLoading(false);
    }
  }

  async function loadTracks(p: Playlist) {
    setTracksLoading(true);
    try {
      setTracks(await listPlaylistTracks(p.id));
    } catch (e) {
      setError(friendlyError(e));
    } finally {
      setTracksLoading(false);
    }
  }

  useEffect(() => {
    void loadPlaylists();
  }, []);

  // 批量下载进度事件
  useEffect(() => {
    let un: (() => void) | undefined;
    let cancelled = false;
    listen<{ playlist_id: number; index: number; total: number; title: string; ok: boolean; message: string }>(
      "playlist-download-progress",
      (e) => {
        const d = e.payload;
        setDl({ index: d.index, total: d.total, title: d.title });
      },
    )
      .then((f) => {
        if (cancelled) f();
        else un = f;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      un?.();
    };
  }, []);

  /** 歌单曲目 -> 任务队列用的 Song */
  function trackToSong(t: PlaylistTrack): Song {
    return {
      mid: t.songmid ?? "",
      name: t.title,
      subtitle: "",
      interval: 0,
      singer: [{ mid: "", name: t.artist || "未知歌手" }],
      album: { mid: t.album_mid ?? "", name: "", pmid: "" },
      file: {
        media_mid: t.media_mid ?? "",
        size_flac: 0,
        size_320mp3: 0,
        size_192ogg: 0,
        size_128mp3: 0,
      },
      source: t.source,
      // 导入时已把封面下到本地, 队列里直接用它
      cover_url: t.cover ?? "",
    };
  }

  /** 入队下载 (进度/结果都进「下载队列」), 完成后回填歌单状态 */
  function enqueueTrack(t: PlaylistTrack, quality: number, neQuality: number) {
    if (!selected) return;
    startDownload({
      song: trackToSong(t),
      singerName: t.artist || "未知歌手",
      outputDir: settings.output_dir,
      saveCover: settings.save_cover,
      authst,
      uin,
      quality,
      musicU: ne?.music_u ?? "",
      neteaseQuality: neQuality,
      onDone: (r) => {
        void markPlaylistTrackDownloaded({
          playlistId: selected.id,
          songmid: t.songmid ?? "",
          path: r.output_path,
          cover: r.cover_path || null,
          lyric: r.lyric_path || null,
          format: r.format,
          size: r.size ?? 0,
        }).then(() => {
          void loadTracks(selected);
          void loadPlaylists();
        }).catch((e) => {
          setDlMsg(`回写歌单状态失败: ${friendlyError(e)}`);
        });
      },
    });
  }

  // 歌单卡片拖拽排序 (永久保存)
  const listDrag = useDragSort(playlists, (next) => {
    setPlaylists(next);
    void reorderPlaylists(next.map((p) => p.id)).catch(() =>
      setError("歌单排序保存失败"),
    );
  });

  /** 单曲下载: 展开该行内的音质选择 */
  function downloadOne(t: PlaylistTrack) {
    if (!selected || !t.songmid) return;
    setQPick(null);
    setOnePick((prev) => (prev?.id === t.id ? null : t));
  }

  /** 选定音质后入队 */
  function enqueueOne(t: PlaylistTrack, qValue: number, qLabel: string) {
    const isNe = t.source === "netease";
    if (isNe) {
      enqueueTrack(t, settings.quality, qValue);
    } else {
      enqueueTrack(t, qValue, settings.netease_quality);
    }
    setDlMsg(`「${t.title}」已加入下载队列 · ${qLabel}`);
    setOnePick(null);
  }

  /** 批量下载未下载曲目 (quality 由弹窗选择) */
  /** 批量下载: 全部加入下载队列 */
  function downloadAll(quality: number) {
    if (!selected) {
      setDlMsg("请先打开一个歌单");
      return;
    }
    const pending = tracks.filter((t) => !t.downloaded);
    if (pending.length === 0) {
      setDlMsg("没有未下载的歌曲");
      return;
    }
    if (pending.some((t) => t.source === "netease") && !ne?.music_u) {
      setDlMsg("网易云音乐未检测到登录态，先点侧边栏「网易云音乐」卡片检测");
      return;
    }
    if (pending.some((t) => t.source !== "netease") && !authst) {
      setDlMsg("QQ 音乐未检测到登录态，先点侧边栏「QQ 音乐」卡片检测");
      return;
    }
    setQPick(null);
    const neQ =
      quality === settings.quality ? settings.netease_quality : quality;
    for (const t of pending) {
      enqueueTrack(t, quality, neQ);
    }
    setDlMsg(
      `已把 ${pending.length} 首加入下载队列 · ${qualityLabel(quality)}（进度去「下载队列」看）`,
    );
  }

  function openDetail(p: Playlist) {
    setSelected(p);
    setTracks([]);
    void loadTracks(p);
  }

  async function submitCreate() {
    const name = nameInput.trim();
    if (!name) return;
    try {
      await createPlaylist(name);
      setNameModal(false);
      setNameInput("");
      await loadPlaylists();
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  function openRename(p: Playlist) {
    setRenameInput(p.name);
    setRenameTarget(p);
  }

  async function submitRename() {
    if (!renameTarget) return;
    const name = renameInput.trim();
    if (!name) return;
    try {
      await renamePlaylist(renameTarget.id, name);
      setRenameTarget(null);
      const list = await listPlaylists();
      setPlaylists(list);
      setSelected((prev) =>
        prev && prev.id === renameTarget.id ? { ...prev, name } : prev,
      );
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  async function doDelete(p: Playlist) {
    try {
      await deletePlaylist(p.id);
      setConfirmDel(null);
      if (selected?.id === p.id) setSelected(null);
      await loadPlaylists();
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  async function removeTrack(t: PlaylistTrack) {
    try {
      await removeTrackFromPlaylist(t.id);
      if (selected) {
        await loadTracks(selected);
        const list = await listPlaylists();
        setPlaylists(list);
        // 移除后封面可能变回"最新歌曲", 同步选中项
        const fresh = list.find((x) => x.id === selected.id);
        if (fresh) setSelected(fresh);
      }
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  async function applyCover(cover: string | null) {
    if (!selected) return;
    try {
      await setPlaylistCover(selected.id, cover);
      setCoverModal(false);
      const list = await listPlaylists();
      setPlaylists(list);
      const fresh = list.find((x) => x.id === selected.id);
      if (fresh) setSelected(fresh);
    } catch (e) {
      setError(friendlyError(e));
    }
  }

  function playTrack(t: PlaylistTrack) {
    if (!t.downloaded) {
      setDlMsg("这首歌还没下载，点上方「下载全部未下载」");
      setTimeout(() => setDlMsg(""), 2600);
      return;
    }
    const queue = tracks.map((x) =>
      pathToPlayer(x.path, x.cover, x.title, x.artist, x.lyric),
    );
    player.play(pathToPlayer(t.path, t.cover, t.title, t.artist, t.lyric), queue);
    player.setExpanded(true);
  }

  // 曲目拖拽排序 (持久化到 sort_order)
  /** 歌单内搜索: 按歌名/歌手过滤 (过滤时禁用拖拽, 避免索引错位) */
  const [trackQuery, setTrackQuery] = useState("");
  const shownTracks = useMemo(() => {
    const q = trackQuery.trim().toLowerCase();
    const list = tracks.map((t, i) => ({ t, idx: i }));
    if (!q) return list;
    return list.filter(({ t }) =>
      `${t.title} ${t.artist}`.toLowerCase().includes(q),
    );
  }, [tracks, trackQuery]);

  const drag = useDragSort(tracks, (next) => {
    setTracks(next);
    player.syncQueue(
      next.map((x) => pathToPlayer(x.path, x.cover, x.title, x.artist, x.lyric)),
    );
    if (selected) {
      reorderPlaylistTracks(
        selected.id,
        next.map((t) => t.path),
      ).catch((e) => setError(friendlyError(e)));
    }
  }, trackQuery.trim() === "");

  // 歌单内可用的封面候选 (去重)
  const coverCandidates = useMemo(() => {
    const seen = new Set<string>();
    const out: { cover: string; title: string }[] = [];
    for (const t of tracks) {
      if (t.cover && !seen.has(t.cover)) {
        seen.add(t.cover);
        out.push({ cover: t.cover, title: t.title });
      }
    }
    return out;
  }, [tracks]);

  // 改名弹窗 (详情页与列表页都要渲染, 否则会等退出后状态才变化)
  const renameModal = (
    <Modal
      open={!!renameTarget}
      title="修改歌单名字"
      onClose={() => setRenameTarget(null)}
      footer={
        <>
          <button className="ghost-btn" onClick={() => setRenameTarget(null)}>
            取消
          </button>
          <button
            className="primary-btn"
            onClick={() => void submitRename()}
            disabled={!renameInput.trim()}
          >
            保存
          </button>
        </>
      }
    >
      <input
        className="text-input"
        placeholder="输入新的歌单名字…"
        value={renameInput}
        autoFocus
        onChange={(e) => setRenameInput(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") void submitRename();
        }}
      />
    </Modal>
  );

  // ---------------- 详情 ----------------
  if (selected) {
    return (
      <>
      <div className="playlist-view">
        <div className="page-head">
          <div className="pl-detail-head">
            <button className="icon-btn pl-back" onClick={() => setSelected(null)} title="返回">
              ←
            </button>
            <Cover src={selected.cover} className="pl-detail-cover" rounded={12} />
            <div>
              <div className="page-title pl-title-row">
                <SrcTag source={selected.source} />
                <span className="ellipsis">{selected.name}</span>
                <button
                  className="icon-btn pl-rename-btn"
                  onClick={() => openRename(selected)}
                  title="修改歌单名字"
                >
                  ✎
                </button>
              </div>
              <div className="page-sub">{tracks.length} 首歌曲</div>
            </div>
          </div>
          <div className="pl-detail-actions">
            {tracks.some((t) => !t.downloaded) && (
              <button
                className="primary-btn"
                onClick={() => {
                  const pending = tracks.filter((t) => !t.downloaded);
                  if (pending.some((t) => t.source === "netease") && !ne?.music_u) {
                    setDlMsg("网易云音乐未检测到登录态，先点侧边栏「网易云音乐」卡片检测");
                    return;
                  }
                  if (pending.some((t) => t.source !== "netease") && !authst) {
                    setDlMsg("QQ 音乐未检测到登录态，先点侧边栏「QQ 音乐」卡片检测");
                    return;
                  }
                  setOnePick(null);
                  setQPick(settings.quality);
                }}
                disabled={!!dl}
              >
                {dl ? <Spinner size={13} label="下载中" /> : `⬇ 下载全部未下载（${tracks.filter((t) => !t.downloaded).length}）`}
              </button>
            )}
            <button className="ghost-btn" onClick={() => setAddModal(true)}>
              ＋ 添加歌曲
            </button>
            <button className="ghost-btn" onClick={() => setCoverModal(true)}>
              🖼 封面
            </button>
            <button className="ghost-btn" onClick={() => void loadTracks(selected)}>
              刷新
            </button>
          </div>

          {/* 批量下载: 贴按钮弹出的音质小弹窗 (不再在页面顶部, 滚动到下方也能看到) */}
          {qPick !== null && (
            <div className="qpick-pop pl-batch-pop" onClick={(e) => e.stopPropagation()}>
              <div className="qpick-pop-head">
                <span className="ellipsis">选择下载音质</span>
                <span className="qpick-pop-sub">
                  {tracks.filter((t) => !t.downloaded).length} 首
                </span>
                <button
                  className="icon-btn"
                  onClick={() => setQPick(null)}
                  title="关闭"
                >
                  ✕
                </button>
              </div>
              <div className="qpick-pop-list">
                {QUALITY_OPTIONS.map((q) => (
                  <button
                    key={q.value}
                    className="qpick-pop-item"
                    onClick={() => downloadAll(q.value)}
                    title={q.hint}
                  >
                    <span className="qpick-badge">{q.badge}</span>
                    <span className="ellipsis">{q.label}</span>
                  </button>
                ))}
              </div>
            </div>
          )}

          {/* 歌单内搜索: 按歌名/歌手过滤 */}
          <div className="pl-search">
            <span className="pl-search-icon">🔍</span>
            <input
              className="pl-search-input"
              placeholder="在这个歌单里搜索歌曲 / 歌手"
              value={trackQuery}
              onChange={(e) => setTrackQuery(e.target.value)}
            />
            {trackQuery && (
              <button
                className="icon-btn"
                onClick={() => setTrackQuery("")}
                title="清除搜索"
              >
                ✕
              </button>
            )}
            <span className="pl-search-count">
              {trackQuery.trim()
                ? `${shownTracks.length} / ${tracks.length}`
                : `${tracks.length} 首`}
            </span>
          </div>
        </div>

        {error && <div className="pl-error">{error}</div>}
        {dlMsg && <div className="pl-notice">{dlMsg}</div>}

        {dl && (
          <div className="pl-dlbar">
            <div className="pl-dlbar-top">
              <span className="ellipsis">
                {dl.index}/{dl.total} · {dl.title}
              </span>
              <span className="pl-dlbar-pct">
                {dl.total > 0 ? Math.round((dl.index / dl.total) * 100) : 0}%
              </span>
            </div>
            <div className="pl-dlbar-track">
              <div
                className="pl-dlbar-fill"
                style={{ width: `${dl.total > 0 ? (dl.index / dl.total) * 100 : 0}%` }}
              />
            </div>
          </div>
        )}

        {tracksLoading && tracks.length === 0 ? (
          <LoadingBlock text="读取歌单…" />
        ) : tracks.length === 0 ? (
          <div className="lib-empty">
            <div className="empty-icon">♫</div>
            <div className="lib-empty-title">这个歌单还是空的</div>
            <div className="lib-empty-sub">
              去「本地音乐」页面，点行尾的 ＋ 就能加进来
            </div>
          </div>
        ) : (
          <div className="pl-track-list" ref={drag.containerRef}>
            {shownTracks.map(({ t, idx: i }) => {
              const isCur = player.current?.key === t.path;
              return (
                <div
                  className={`pl-track ${isCur ? "current" : ""} ${!t.downloaded ? "pending" : ""} ${
                    drag.dragIndex === i ? "dragging" : ""
                  } ${
                    drag.overIndex === i && drag.dragIndex !== i ? "drag-over" : ""
                  }`}
                  key={t.id}
                  data-drag-idx={i}
                  onPointerDown={(e) => drag.start(i, e)}
                >
                  {trackQuery.trim() === "" ? (
                    <span className="drag-handle" title="拖动调整顺序">
                      ⠿
                    </span>
                  ) : (
                    <span className="drag-handle drag-handle-off" title="搜索时不能拖动排序">
                      ⠿
                    </span>
                  )}
                  <button
                    className="lib-row-play"
                    onClick={() => playTrack(t)}
                    title={isCur && player.playing ? "暂停" : "播放"}
                  >
                    {isCur && player.playing ? "⏸" : "▶"}
                  </button>
                  <button className="pl-track-cover" onClick={() => playTrack(t)}>
                    <Cover src={t.cover} className="pl-cover" rounded={9} />
                    <span className="pl-play-mask">▶</span>
                  </button>
                  <div className="pl-track-info">
                    <div className="pl-track-title ellipsis">
                      {!t.downloaded && <span className="pl-pending-tag">未下载</span>}
                      <SrcTag source={t.source} />
                      {t.title}
                    </div>
                    <div className="pl-track-artist ellipsis">{t.artist || "未知歌手"}</div>
                  </div>

                  <span className="lib-badges">
                    {t.lyric && (
                      <span className="lib-badge lyric" title="含歌词">
                        词
                      </span>
                    )}
                    {t.cover && (
                      <span className="lib-badge cover" title="含封面">
                        图
                      </span>
                    )}
                  </span>

                  <span className="pl-track-ext">
                    {t.format
                      ? t.format.toUpperCase()
                      : t.downloaded
                        ? "文件缺失"
                        : qualityOf(settings.quality).badge}
                  </span>
                  <span
                    className="pl-track-size"
                    title={t.downloaded ? "实际大小" : "预估大小"}
                  >
                    {t.size > 0
                      ? `${t.downloaded ? "" : "~"}${formatSize(t.size)}`
                      : t.downloaded
                        ? "文件缺失"
                        : "待下载"}
                  </span>
                  <span className="pl-track-index">{i + 1}</span>

                  {!t.downloaded && (
                    <button
                      className="row-btn row-btn-dl"
                      onClick={(e) => {
                        e.stopPropagation();
                        downloadOne(t);
                      }}
                      title="只下载这一首"
                    >
                      ⬇
                    </button>
                  )}
                  <button
                    className="row-btn row-btn-next"
                    onClick={() =>
                      player.playNext(pathToPlayer(t.path, t.cover, t.title, t.artist, t.lyric))
                    }
                    disabled={!t.downloaded}
                    title={t.downloaded ? "下一首播放" : "下载后才能播放"}
                  >
                    ⏭
                  </button>
                  {onePick?.id === t.id && (
                    <div
                      className="qpick-row-pop"
                      onClick={(e) => e.stopPropagation()}
                    >
                      <div className="qpick-pop-head">
                        <span className="ellipsis">选择音质</span>
                        <span className="qpick-pop-sub">
                          {t.source === "netease" ? "网易云" : "QQ"}
                        </span>
                        <button
                          className="icon-btn"
                          onClick={() => setOnePick(null)}
                          title="关闭"
                        >
                          ✕
                        </button>
                      </div>
                      <div className="qpick-pop-list">
                        {(t.source === "netease"
                          ? NETEASE_QUALITY_OPTIONS
                          : QUALITY_OPTIONS
                        ).map((q) => (
                          <button
                            key={q.value}
                            className="qpick-pop-item"
                            onClick={() => enqueueOne(t, q.value, q.label)}
                            title={q.hint}
                          >
                            <span className="qpick-badge">{q.badge}</span>
                            <span className="ellipsis">{q.label}</span>
                          </button>
                        ))}
                      </div>
                    </div>
                  )}
                  <button
                    className="row-btn"
                    disabled={!t.downloaded}
                    onClick={() => {
                      setOnePick(null);
                      setAddOther({
                        path: t.path,
                        title: t.title,
                        artist: t.artist,
                        cover: t.cover,
                      });
                    }}
                    title={t.downloaded ? "添加到其它歌单" : "下载后才能加入其它歌单"}
                  >
                    ＋
                  </button>
                  <button
                    className="row-btn row-btn-del"
                    onClick={() => removeTrack(t)}
                    title="从歌单移除"
                  >
                    🗑
                  </button>
                </div>
              );
            })}
            {trackQuery.trim() !== "" && shownTracks.length === 0 && (
              <div className="pl-search-empty">
                这个歌单里没有包含「{trackQuery}」的歌曲
              </div>
            )}
          </div>
        )}

        <AddSongsModal
          open={addModal}
          playlistId={selected.id}
          existingPaths={tracks.map((t) => t.path)}
          onClose={() => setAddModal(false)}
          onAdded={() => {
            void loadTracks(selected);
            void loadPlaylists();
          }}
        />

        {/* 封面选择 */}
        <Modal
          open={coverModal}
          title="设置歌单封面"
          onClose={() => setCoverModal(false)}
          width={470}
        >
          <div className="cover-pick-tip">
            默认使用「最新加入歌曲」的封面，也可以从歌单里挑一张固定下来。
          </div>
          {coverCandidates.length === 0 ? (
            <div className="add-empty">这个歌单里还没有带封面的歌曲</div>
          ) : (
            <div className="cover-pick-grid">
              {coverCandidates.map((c) => (
                <button
                  key={c.cover}
                  className={`cover-pick-item ${
                    selected.cover === c.cover ? "active" : ""
                  }`}
                  onClick={() => void applyCover(c.cover)}
                  title={c.title}
                >
                  <Cover src={c.cover} className="cover-pick-img" rounded={10} />
                </button>
              ))}
            </div>
          )}
          <div className="cover-pick-foot">
            <button className="ghost-btn" onClick={() => void applyCover(null)}>
              恢复默认（最新歌曲封面）
            </button>
          </div>
        </Modal>
      </div>

      {/* 详情页也要渲染这两个弹层, 否则点了只会在退出歌单后才冒出来 */}
      <AddToPlaylistModal
        open={!!addOther}
        target={addOther}
        onClose={() => setAddOther(null)}
      />
      <ImportQqModal
        open={importOpen}
        authst={authst}
        uin={uin}
        ne={ne ?? null}
        onClose={() => setImportOpen(false)}
        onImported={() => void loadPlaylists()}
      />
      {renameModal}
      </>
    );
  }

  // ---------------- 列表 ----------------
  return (
    <div className="playlist-view">
      <div className="page-head pl-list-head">
        <div>
          <div className="page-title">我的歌单</div>
          <div className="page-sub">{playlists.length} 个歌单</div>
        </div>
        <div className="pl-head-actions">
          <button className="ghost-btn" onClick={() => setImportOpen(true)}>
            ⬇ 导入外部歌单
          </button>
          <button
            className="primary-btn"
            onClick={() => {
              setNameInput("");
              setNameModal(true);
            }}
          >
            ＋ 新建歌单
          </button>
        </div>
      </div>

      {error && <div className="pl-error">{error}</div>}

      {loading ? (
        <LoadingBlock text="读取歌单…" />
      ) : (
        <div className="pl-grid" ref={listDrag.containerRef}>
          {playlists.map((p, idx) => (
            <div
              className={`pl-card ${
                listDrag.dragIndex === idx ? "dragging" : ""
              } ${
                listDrag.overIndex === idx && listDrag.dragIndex !== idx
                  ? "drag-over"
                  : ""
              }`}
              key={p.id}
              data-drag-idx={idx}
              onPointerDown={(e) => listDrag.start(idx, e)}
              onClick={() => openDetail(p)}
            >
              <div className="pl-card-cover-wrap">
                {p.cover ? (
                  <Cover src={p.cover} className="pl-card-cover" rounded={16} />
                ) : (
                  <div className={`pl-card-cover pl-tone-${idx % 5}`}>
                    <span className="pl-card-note">♫</span>
                  </div>
                )}
                <button
                  className="pl-card-edit"
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={(e) => {
                    e.stopPropagation();
                    openRename(p);
                  }}
                  title="修改歌单名字"
                >
                  ✎
                </button>
                <button
                  className="pl-card-del"
                  onClick={(e) => {
                    e.stopPropagation();
                    setConfirmDel(p);
                  }}
                  title="删除歌单"
                >
                  ✕
                </button>
              </div>
              <div className="pl-card-name ellipsis">
                <SrcTag source={p.source} />
                {p.name}
              </div>
              <div className="pl-card-count">{p.track_count} 首</div>
            </div>
          ))}

          <div
            className="pl-card pl-card-new"
            onClick={() => {
              setNameInput("");
              setNameModal(true);
            }}
          >
            <div className="pl-card-cover pl-new-cover">
              <span className="pl-new-plus">＋</span>
            </div>
            <div className="pl-card-name">新建歌单</div>
            <div className="pl-card-count">把喜欢的歌收进来</div>
          </div>
        </div>
      )}


      <AddToPlaylistModal
        open={!!addOther}
        target={addOther}
        onClose={() => setAddOther(null)}
      />

      <ImportQqModal
        open={importOpen}
        authst={authst}
        uin={uin}
        ne={ne ?? null}
        onClose={() => setImportOpen(false)}
        onImported={() => void loadPlaylists()}
      />

      {renameModal}

      <Modal
        open={nameModal}
        title="新建歌单"
        onClose={() => setNameModal(false)}
        footer={
          <>
            <button className="ghost-btn" onClick={() => setNameModal(false)}>
              取消
            </button>
            <button
              className="primary-btn"
              onClick={submitCreate}
              disabled={!nameInput.trim()}
            >
              创建
            </button>
          </>
        }
      >
        <input
          className="text-input"
          placeholder="给歌单起个名字…"
          value={nameInput}
          autoFocus
          onChange={(e) => setNameInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") void submitCreate();
          }}
        />
      </Modal>

      <Modal
        open={!!confirmDel}
        title="删除歌单"
        onClose={() => setConfirmDel(null)}
        footer={
          <>
            <button className="ghost-btn" onClick={() => setConfirmDel(null)}>
              取消
            </button>
            <button
              className="primary-btn pl-del-btn"
              onClick={() => confirmDel && void doDelete(confirmDel)}
            >
              删除
            </button>
          </>
        }
      >
        确定删除歌单「{confirmDel?.name}」吗？歌单里的歌曲文件不会被删除，只是移除记录。
      </Modal>
    </div>
  );
}
