// 一键导入歌单 (QQ 音乐 / 网易云音乐)
import { useEffect, useMemo, useState } from "react";
import {
  importNeteasePlaylist,
  importQqPlaylist,
  listNeteasePlaylists,
  listQqPlaylists,
} from "../lib/api";
import { useSettings } from "../lib/settings";
import type { NeLogin, NePlaylist, QqPlaylist } from "../types";
import { Cover, LoadingBlock, Modal, Spinner, friendlyError } from "../lib/ui";

type Tab = "qq-created" | "qq-fav" | "ne-created" | "ne-fav";

interface Row {
  id: string;
  name: string;
  cover: string;
  count: number;
}

export function ImportQqModal({
  open,
  authst,
  uin,
  ne,
  onClose,
  onImported,
}: {
  open: boolean;
  authst: string;
  uin: string;
  ne: NeLogin | null;
  onClose: () => void;
  onImported: () => void;
}) {
  const { settings } = useSettings();
  const [qq, setQq] = useState<QqPlaylist[]>([]);
  const [neList, setNeList] = useState<NePlaylist[]>([]);
  const [loading, setLoading] = useState(false);
  const [neLoading, setNeLoading] = useState(false);
  const [error, setError] = useState("");
  const [tab, setTab] = useState<Tab>("qq-created");
  const [importing, setImporting] = useState("");
  const [result, setResult] = useState("");

  const neReady = !!ne?.found;

  useEffect(() => {
    if (!open) return;
    setResult("");
    setError("");

    if (authst) {
      setLoading(true);
      listQqPlaylists(authst, uin)
        .then((ls) => {
          setQq(ls);
          if (!ls.some((l) => l.kind === "created") && ls.some((l) => l.kind === "fav")) {
            setTab("qq-fav");
          }
        })
        .catch((e) => setError(friendlyError(e)))
        .finally(() => setLoading(false));
    }

    if (neReady) {
      setNeLoading(true);
      listNeteasePlaylists(ne!.music_u, ne!.user_id)
        .then(setNeList)
        .catch((e) => setError(friendlyError(e)))
        .finally(() => setNeLoading(false));
    }
  }, [open, authst, uin, neReady, ne]);

  const rows: Row[] = useMemo(() => {
    if (tab.startsWith("qq")) {
      const kind = tab === "qq-created" ? "created" : "fav";
      return qq
        .filter((x) => x.kind === kind)
        .map((x) => ({ id: x.id, name: x.name, cover: x.cover, count: x.song_count }));
    }
    const kind = tab === "ne-created" ? "created" : "fav";
    return neList
      .filter((x) => x.kind === kind)
      .map((x) => ({ id: x.id, name: x.name, cover: x.cover, count: x.song_count }));
  }, [tab, qq, neList]);

  async function doImport(r: Row) {
    if (importing) return;
    setImporting(r.id);
    setResult("");
    setError("");
    try {
      const res = tab.startsWith("qq")
        ? await importQqPlaylist({
            qqId: r.id,
            coverUrl: r.cover,
            authst,
            uin,
            outputDir: settings.output_dir,
            quality: settings.quality,
          })
        : await importNeteasePlaylist({
            playlistId: r.id,
            coverUrl: r.cover,
            musicU: ne?.music_u ?? "",
            outputDir: settings.output_dir,
            quality: settings.netease_quality,
          });
      setResult(
        `已导入「${res.name}」：${res.total} 首 · ${res.covers_saved} 张封面已保存 · 歌曲待下载`,
      );
      onImported();
    } catch (e) {
      setError(friendlyError(e));
    } finally {
      setImporting("");
    }
  }

  const TABS: { key: Tab; label: string; disabled?: boolean }[] = [
    { key: "qq-created", label: "QQ 创建", disabled: !authst },
    { key: "qq-fav", label: "QQ 收藏", disabled: !authst },
    { key: "ne-created", label: "网易创建", disabled: !neReady },
    { key: "ne-fav", label: "网易收藏", disabled: !neReady },
  ];

  const busy = tab.startsWith("qq") ? loading : neLoading;

  return (
    <Modal open={open} title="导入歌单" onClose={onClose} width={580}>
      <div className="iq-tabs">
        {TABS.map((t) => (
          <button
            key={t.key}
            className={`iq-tab ${tab === t.key ? "active" : ""}`}
            disabled={t.disabled}
            onClick={() => setTab(t.key)}
            title={t.disabled ? "该客户端未检测到登录态" : t.label}
          >
            {t.label}
          </button>
        ))}
      </div>

      <div className="iq-tip">
        导入只下载封面并生成歌单，歌曲标记「未下载」；进歌单后可批量下载（按各自音源）。
      </div>

      {error && <div className="pl-error">{error}</div>}
      {result && <div className="iq-result">{result}</div>}

      {busy ? (
        <LoadingBlock text="正在读取歌单…" />
      ) : rows.length === 0 ? (
        <div className="add-empty">
          {tab.startsWith("qq") && !authst
            ? "QQ 音乐未检测到登录态"
            : tab.startsWith("ne") && !neReady
              ? "网易云音乐未检测到登录态"
              : "这个分类下没有歌单"}
        </div>
      ) : (
        <div className="iq-list">
          {rows.map((q) => {
            const isBusy = importing === q.id;
            const isNe = tab.startsWith("ne");
            return (
              <div className="iq-row" key={`${tab}-${q.id}`}>
                <Cover src={q.cover} className="iq-cover" rounded={10} />
                <div className="iq-info">
                  <div className="iq-name ellipsis">
                    <span className={`src-tag ${isNe ? "ne" : "qq"}`}>
                      {isNe ? "网易" : "QQ"}
                    </span>
                    {q.name}
                  </div>
                  <div className="iq-meta">{q.count} 首</div>
                </div>
                <button
                  className="primary-btn iq-btn"
                  disabled={!!importing}
                  onClick={() => void doImport(q)}
                >
                  {isBusy ? <Spinner size={13} label="导入中" /> : "导入"}
                </button>
              </div>
            );
          })}
        </div>
      )}
    </Modal>
  );
}
