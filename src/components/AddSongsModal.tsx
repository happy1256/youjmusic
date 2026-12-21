// 歌单直接添加本地音乐 (多选 + 搜索 + 全选)
import { useEffect, useMemo, useState } from "react";
import { addTrackToPlaylist, scanLocalAudio } from "../lib/api";
import { useSettings } from "../lib/settings";
import { splitTrackName, type LocalTrack } from "../types";
import { Cover, LoadingBlock, Modal, friendlyError } from "../lib/ui";

export function AddSongsModal({
  open,
  playlistId,
  existingPaths,
  onClose,
  onAdded,
}: {
  open: boolean;
  playlistId: number;
  existingPaths: string[];
  onClose: () => void;
  onAdded: () => void;
}) {
  const { settings } = useSettings();
  const [tracks, setTracks] = useState<LocalTrack[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [filter, setFilter] = useState("");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!open) return;
    setPicked(new Set());
    setFilter("");
    setError("");
    setLoading(true);
    scanLocalAudio(settings.output_dir)
      .then(setTracks)
      .catch((e) => setError(friendlyError(e)))
      .finally(() => setLoading(false));
  }, [open, settings.output_dir]);

  const existing = useMemo(() => new Set(existingPaths), [existingPaths]);

  const shown = useMemo(() => {
    const k = filter.trim().toLowerCase();
    const base = k ? tracks.filter((t) => t.name.toLowerCase().includes(k)) : tracks;
    return base;
  }, [tracks, filter]);

  function toggle(path: string) {
    setPicked((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  }

  function toggleAll() {
    const addable = shown.filter((t) => !existing.has(t.path));
    const allPicked = addable.every((t) => picked.has(t.path));
    setPicked((prev) => {
      const next = new Set(prev);
      for (const t of addable) {
        if (allPicked) next.delete(t.path);
        else next.add(t.path);
      }
      return next;
    });
  }

  async function confirm() {
    if (picked.size === 0) return;
    setSaving(true);
    try {
      for (const path of picked) {
        const t = tracks.find((x) => x.path === path);
        if (!t) continue;
        const { title, artist } = splitTrackName(t.name);
        await addTrackToPlaylist({
          playlistId,
          path: t.path,
          title,
          artist,
          cover: t.cover,
        });
      }
      onAdded();
      onClose();
    } catch (e) {
      setError(friendlyError(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Modal
      open={open}
      title="添加本地音乐"
      onClose={onClose}
      width={560}
      footer={
        <>
          <span className="pick-count">
            已选 {picked.size} 首
          </span>
          <button className="ghost-btn" onClick={onClose}>
            取消
          </button>
          <button
            className="primary-btn"
            disabled={picked.size === 0 || saving}
            onClick={confirm}
          >
            {saving ? "添加中…" : `添加 ${picked.size} 首`}
          </button>
        </>
      }
    >
      <div className="pick-toolbar">
        <input
          className="text-input"
          placeholder="搜索本地歌曲…"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
        <button className="ghost-btn" onClick={toggleAll}>
          全选/取消
        </button>
      </div>

      {error && <div className="pl-error">{error}</div>}

      {loading ? (
        <LoadingBlock text="扫描本地音乐…" />
      ) : shown.length === 0 ? (
        <div className="add-empty">本地目录没有歌曲，先下载几首吧</div>
      ) : (
        <div className="pick-list">
          {shown.map((t) => {
            const { title, artist } = splitTrackName(t.name);
            const inList = existing.has(t.path);
            const on = picked.has(t.path);
            return (
              <button
                key={t.path}
                className={`pick-row ${on ? "on" : ""} ${inList ? "disabled" : ""}`}
                disabled={inList}
                onClick={() => toggle(t.path)}
                title={inList ? "已在歌单中" : title}
              >
                <span className={`pick-check ${on ? "on" : ""}`}>{on ? "✓" : ""}</span>
                <Cover src={t.cover} className="pick-cover" rounded={8} />
                <span className="pick-info">
                  <span className="pick-title ellipsis">{title}</span>
                  <span className="pick-artist ellipsis">{artist || "未知歌手"}</span>
                </span>
                {inList && <span className="pick-in">已在歌单</span>}
              </button>
            );
          })}
        </div>
      )}
    </Modal>
  );
}
