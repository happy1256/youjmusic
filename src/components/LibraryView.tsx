import { useEffect, useMemo, useState } from "react";
import { deleteLocalTrack, openFolder, reorderLocalTracks, scanLocalAudio } from "../lib/api";
import { useSettings } from "../lib/settings";
import { usePlayer } from "../lib/player";
import { localToPlayer } from "../lib/track";
import { useDragSort } from "../lib/useDragSort";
import { formatSize, splitTrackName, type LocalTrack } from "../types";
import { Cover, LoadingBlock, Modal, SrcTag, friendlyError } from "../lib/ui";
import { AddToPlaylistModal, type AddTarget } from "./AddToPlaylist";
import "../styles/library.css";

export function LibraryView() {
  const { settings } = useSettings();
  const player = usePlayer();
  const [tracks, setTracks] = useState<LocalTrack[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [filter, setFilter] = useState("");
  /** 视图: 列表 / 按歌手分组 */
  const [groupBy, setGroupBy] = useState<"none" | "singer">("none");
  const [addTarget, setAddTarget] = useState<AddTarget | null>(null);
  const [confirmDel, setConfirmDel] = useState<LocalTrack | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [tipMsg, setTipMsg] = useState("");

  async function scan() {
    if (!settings.output_dir) return;
    setLoading(true);
    setError("");
    try {
      const list = await scanLocalAudio(settings.output_dir);
      setTracks(list);
      if (list.length === 0) setError("目录下还没有音频文件，去搜索页下载一首吧");
    } catch (e) {
      setError(friendlyError(e));
      setTracks([]);
    } finally {
      setLoading(false);
    }
  }

  // 目录变化时自动重新扫描
  useEffect(() => {
    void scan();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings.output_dir]);

  const shown = useMemo(() => {
    const k = filter.trim().toLowerCase();
    if (!k) return tracks;
    return tracks.filter((t) => t.name.toLowerCase().includes(k));
  }, [tracks, filter]);

  const queue = useMemo(() => shown.map(localToPlayer), [shown]);

  /** 按歌手分组 (歌手取文件名 "歌手 - 歌名" 的前半段) */
  const sections = useMemo(() => {
    if (groupBy !== "singer") return [];
    const map = new Map<string, LocalTrack[]>();
    for (const t of shown) {
      const { artist } = splitTrackName(t.name);
      const k = artist || "未知歌手";
      if (!map.has(k)) map.set(k, []);
      map.get(k)!.push(t);
    }
    return [...map.entries()]
      .sort((a, b) => a[0].localeCompare(b[0], "zh-CN"))
      .map(([name, items]) => ({ name, items }));
  }, [shown, groupBy]);

  // 有筛选词时禁用排序 (否则顺序会被打乱)
  const canSort = !filter.trim();
  const drag = useDragSort(
    shown,
    (next) => {
      // 立即反映到界面, 再持久化
      setTracks(next);
      player.syncQueue(next.map(localToPlayer));
      reorderLocalTracks(next.map((t) => t.path)).catch((e) =>
        setError(friendlyError(e)),
      );
    },
    canSort,
  );

  function play(t: LocalTrack) {
    player.play(localToPlayer(t), queue);
    player.setExpanded(true);
  }

  function openAdd(t: LocalTrack) {
    const { title, artist } = splitTrackName(t.name);
    setAddTarget({ path: t.path, title, artist, cover: t.cover });
  }

  /** 删除: 音频 + 封面 + 歌词 一并删除 */
  async function doDelete(t: LocalTrack) {
    setDeleting(true);
    try {
      const removed = await deleteLocalTrack(t.path);
      setConfirmDel(null);
      // 正在播的歌被删了 -> 停掉
      if (player.current?.key === t.path) player.toggle();
      setTracks((prev) => prev.filter((x) => x.path !== t.path));
      setTipMsg(`已删除 ${removed.length} 个文件`);
    } catch (e) {
      setConfirmDel(null);
      setError(friendlyError(e));
      setTimeout(() => setError(""), 3000);
    } finally {
      setDeleting(false);
    }
  }

  return (
    <div className="library-view">
      <div className="page-head">
        <div>
          <div className="page-title">本地音乐</div>
          <div className="page-sub ellipsis" title={settings.output_dir}>
            {settings.output_dir || "尚未设置下载目录"} · {tracks.length} 首
          </div>
        </div>
        <div className="lib-actions">
          <input
            className="text-input lib-filter"
            placeholder="筛选本地歌曲…"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
          />
          <button
            className={`ghost-btn ${groupBy === "singer" ? "active" : ""}`}
            onClick={() =>
              setGroupBy((g) => (g === "singer" ? "none" : "singer"))
            }
            title="按歌手分组浏览"
          >
            {groupBy === "singer" ? "≡ 列表" : "☰ 按歌手"}
          </button>
          <button
            className="ghost-btn"
            onClick={() => {
              if (!settings.output_dir) return;
              openFolder(settings.output_dir).catch((e) => setError(friendlyError(e)));
            }}
            disabled={!settings.output_dir}
            title="在文件管理器中打开本地音乐文件夹"
          >
            📂 打开文件夹
          </button>
          <button className="ghost-btn" onClick={scan} disabled={loading}>
            {loading ? "扫描中…" : "刷新"}
          </button>
        </div>
      </div>

      {loading && tracks.length === 0 ? (
        <LoadingBlock text="正在扫描本地音乐…" />
      ) : error && tracks.length === 0 ? (
        <div className="lib-empty">
          <div className="empty-icon">🎧</div>
          <div className="lib-empty-title">{error}</div>
          <div className="lib-empty-sub">
            可以在「设置」里修改下载目录，下载的歌曲会自动保存在那里
          </div>
        </div>
      ) : groupBy === "singer" ? (
        <div className="lib-groups">
          {sections.map((sec) => (
            <div className="lib-group" key={sec.name}>
              <div className="lib-group-head">
                <span className="lib-group-name">{sec.name}</span>
                <span className="lib-group-count">{sec.items.length} 首</span>
              </div>
              {sec.items.map((t) => {
                const { title, artist } = splitTrackName(t.name);
                const isCurrent = player.current?.key === t.path;
                return (
                  <div
                    className={`lib-row simple ${isCurrent ? "current" : ""}`}
                    key={t.path}
                    onClick={() => play(t)}
                    title="点击播放"
                  >
                    <Cover src={t.cover} className="lib-row-cover" rounded={10} />
                    <div className="lib-row-info">
                      <div className="lib-row-title ellipsis">
                        {isCurrent && <span className="pb-playing-dot" />}
                        <SrcTag source={t.source} />
                        {title}
                      </div>
                      <div className="lib-row-meta ellipsis">
                        {artist || "未知歌手"}
                      </div>
                    </div>
                    <button className="row-btn" title="播放">
                      ▶
                    </button>
                  </div>
                );
              })}
            </div>
          ))}
          {sections.length === 0 && (
            <div className="lib-empty">
              <div className="empty-icon">🎵</div>
              <div className="lib-empty-title">没有匹配的歌曲</div>
              <div className="lib-empty-sub">清空筛选词试试</div>
            </div>
          )}
        </div>
      ) : (
        <div className="lib-list" ref={drag.containerRef}>
          {shown.map((t, i) => {
            const { title, artist } = splitTrackName(t.name);
            const isCurrent = player.current?.key === t.path;
            const playingThis = isCurrent && player.playing;
            return (
              <div
                className={`lib-row ${isCurrent ? "current" : ""} ${
                  drag.dragIndex === i ? "dragging" : ""
                } ${
                  drag.overIndex === i && drag.dragIndex !== i ? "drag-over" : ""
                }`}
                key={t.path}
                data-drag-idx={i}
                onPointerDown={(e) => drag.start(i, e)}
                onDoubleClick={() => play(t)}
              >
                <span
                  className="drag-handle"
                  title={canSort ? "拖动调整顺序" : "清除筛选后可排序"}
                >
                  ⠿
                </span>
                <button
                  className="lib-row-play"
                  onClick={() => play(t)}
                  title={playingThis ? "暂停" : "播放"}
                >
                  {playingThis ? "⏸" : "▶"}
                </button>

                <Cover src={t.cover} className="lib-row-cover" rounded={10} />

                <div className="lib-row-info">
                  <div
                    className="lib-row-title ellipsis"
                    title={title}
                  >
                    {isCurrent && <span className="pb-playing-dot" />}
                    <SrcTag source={t.source} />
                    {title}
                  </div>
                  <div className="lib-row-meta ellipsis">{artist || "未知歌手"}</div>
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

                <span className="lib-row-ext">{t.ext.toUpperCase()}</span>
                <span className="lib-row-size">{formatSize(t.size)}</span>
                <span className="lib-row-index">{i + 1}</span>

                <button
                  className="row-btn row-btn-next"
                  onClick={(e) => {
                    e.stopPropagation();
                    player.playNext(localToPlayer(t));
                  }}
                  title="下一首播放"
                >
                  ⏭
                </button>
                <button
                  className="row-btn"
                  onClick={(e) => {
                    e.stopPropagation();
                    openAdd(t);
                  }}
                  title="添加到歌单"
                >
                  ＋
                </button>
                <button
                  className="row-btn row-btn-del"
                  onClick={(e) => {
                    e.stopPropagation();
                    setConfirmDel(t);
                  }}
                  title="删除（音频+封面+歌词）"
                >
                  🗑
                </button>
              </div>
            );
          })}

          {!loading && shown.length === 0 && tracks.length > 0 && (
            <div className="lib-empty">
              <div className="empty-icon">🔍</div>
              <div className="lib-empty-title">没有匹配的歌曲</div>
            </div>
          )}
        </div>
      )}

      <AddToPlaylistModal
        open={!!addTarget}
        target={addTarget}
        onClose={() => setAddTarget(null)}
      />

      <Modal
        open={!!confirmDel}
        title="删除歌曲"
        onClose={() => setConfirmDel(null)}
        footer={
          <>
            <button className="ghost-btn" onClick={() => setConfirmDel(null)}>
              取消
            </button>
            <button
              className="primary-btn pl-del-btn"
              disabled={deleting}
              onClick={() => confirmDel && void doDelete(confirmDel)}
            >
              {deleting ? "删除中…" : "删除"}
            </button>
          </>
        }
      >
        将删除「{confirmDel && splitTrackName(confirmDel.name).title}」的
        <b> 音频文件、封面图、歌词文件</b>，此操作不可恢复。
      </Modal>

      {tipMsg && <div className="st-toast">{tipMsg}</div>}
    </div>
  );
}
