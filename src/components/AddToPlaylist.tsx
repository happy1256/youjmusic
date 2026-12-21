// 「添加到歌单」弹层: 列出歌单 + 快速新建
import { useEffect, useState } from "react";
import {
  addTrackToPlaylist,
  createPlaylist,
  listPlaylists,
} from "../lib/api";
import type { Playlist } from "../types";
import { Modal, Spinner, Cover, friendlyError } from "../lib/ui";

export interface AddTarget {
  path: string;
  title: string;
  artist: string;
  cover: string | null;
}

export function AddToPlaylistModal({
  open,
  target,
  onClose,
}: {
  open: boolean;
  target: AddTarget | null;
  onClose: () => void;
}) {
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  const [loading, setLoading] = useState(false);
  const [newName, setNewName] = useState("");
  const [creating, setCreating] = useState(false);
  const [tip, setTip] = useState("");

  async function reload() {
    setLoading(true);
    try {
      setPlaylists(await listPlaylists());
    } catch (e) {
      setTip(friendlyError(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    if (open) {
      setTip("");
      setNewName("");
      void reload();
    }
  }, [open]);

  async function pick(p: Playlist) {
    if (!target) return;
    try {
      const added = await addTrackToPlaylist({
        playlistId: p.id,
        path: target.path,
        title: target.title,
        artist: target.artist,
        cover: target.cover,
      });
      setTip(added ? `已添加到「${p.name}」` : `「${p.name}」里已有这首歌`);
      void reload();
      // 成功或已存在都自动关闭, 避免弹窗滞留看起来像卡住
      setTimeout(onClose, added ? 620 : 900);
    } catch (e) {
      setTip(friendlyError(e));
    }
  }

  async function createAndAdd() {
    const name = newName.trim();
    if (!name) return;
    setCreating(true);
    try {
      const id = await createPlaylist(name);
      if (target) {
        await addTrackToPlaylist({
          playlistId: id,
          path: target.path,
          title: target.title,
          artist: target.artist,
          cover: target.cover,
        });
      }
      setTip(`已创建「${name}」并加入`);
      setNewName("");
      void reload();
      setTimeout(onClose, 620);
    } catch (e) {
      setTip(friendlyError(e));
    } finally {
      setCreating(false);
    }
  }

  return (
    <Modal open={open} title="添加到歌单" onClose={onClose} width={430}>
      {target && (
        <div className="add-target">
          <Cover src={target.cover} className="add-target-cover" rounded={10} />
          <div className="add-target-info">
            <div className="add-target-title ellipsis">{target.title}</div>
            <div className="add-target-artist ellipsis">
              {target.artist || "未知歌手"}
            </div>
          </div>
        </div>
      )}

      {loading ? (
        <div className="add-loading">
          <Spinner size={20} label="读取歌单…" />
        </div>
      ) : playlists.length === 0 ? (
        <div className="add-empty">还没有歌单，先创建第一个吧</div>
      ) : (
        <div className="add-list">
          {playlists.map((p) => (
            <button className="add-row" key={p.id} onClick={() => pick(p)}>
              <span className="add-row-icon">♫</span>
              <span className="add-row-name ellipsis">{p.name}</span>
              <span className="add-row-count">{p.track_count} 首</span>
            </button>
          ))}
        </div>
      )}

      <div className="add-new">
        <input
          className="text-input"
          placeholder="新建歌单名称…"
          value={newName}
          onChange={(e) => setNewName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") void createAndAdd();
          }}
        />
        <button
          className="primary-btn add-new-btn"
          onClick={createAndAdd}
          disabled={creating || !newName.trim()}
        >
          {creating ? "创建中…" : "创建并添加"}
        </button>
      </div>

      {tip && <div className="add-tip">{tip}</div>}
    </Modal>
  );
}
