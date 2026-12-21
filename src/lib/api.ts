// Tauri 后端调用封装
import { invoke } from "@tauri-apps/api/core";
import type {
  LoginState,
  SearchResult,
  UnlockResult,
  Settings,
  LocalTrack,
  Playlist,
  PlaylistTrack,
  QqPlaylist,
  ImportResult,
  BatchSummary,
  NeLogin,
  NePlaylist,
  Song,
} from "../types";

export async function searchSong(
  query: string,
  searchType: number,
  pageNum: number,
  authst: string,
  uin: string,
): Promise<SearchResult> {
  return invoke("search_song", {
    query,
    searchType,
    pageNum,
    authst,
    uin,
  });
}

export async function grabLoginState(): Promise<LoginState> {
  return invoke("grab_login_state");
}

export async function downloadAndUnlock(params: {
  taskId: string;
  songmid: string;
  mediaMid: string;
  songName: string;
  singerName: string;
  albumMid: string;
  saveCover: boolean;
  outputDir: string;
  authst: string;
  uin: string;
  quality: number;
}): Promise<UnlockResult> {
  return invoke("download_and_unlock", {
    taskId: params.taskId,
    songmid: params.songmid,
    mediaMid: params.mediaMid,
    songName: params.songName,
    singerName: params.singerName,
    albumMid: params.albumMid,
    saveCover: params.saveCover,
    outputDir: params.outputDir,
    authst: params.authst,
    uin: params.uin,
    quality: params.quality,
  });
}

// ---------------- 设置 ----------------

export async function getSettings(): Promise<Settings> {
  return invoke("get_settings");
}

export async function saveSettings(settings: Settings): Promise<Settings> {
  return invoke("save_settings", { settings });
}

// ---------------- 本地音乐 ----------------

export async function scanLocalAudio(dir: string): Promise<LocalTrack[]> {
  return invoke("scan_local_audio", { dir });
}

export async function readLyric(path: string): Promise<string> {
  return invoke("read_lyric", { path });
}

/** 删除本地歌曲: 音频 + 封面 + 歌词一起删, 返回被删文件列表 */
export async function deleteLocalTrack(path: string): Promise<string[]> {
  return invoke("delete_local_track", { path });
}

// ---------------- 歌单 ----------------

export async function listPlaylists(): Promise<Playlist[]> {
  return invoke("list_playlists");
}

export async function createPlaylist(name: string): Promise<number> {
  return invoke("create_playlist", { name });
}

export async function renamePlaylist(id: number, name: string): Promise<void> {
  return invoke("rename_playlist", { id, name });
}

export async function deletePlaylist(id: number): Promise<void> {
  return invoke("delete_playlist", { id });
}

export async function listPlaylistTracks(playlistId: number): Promise<PlaylistTrack[]> {
  return invoke("list_playlist_tracks", { playlistId });
}

export async function addTrackToPlaylist(params: {
  playlistId: number;
  path: string;
  title: string;
  artist: string;
  cover: string | null;
}): Promise<boolean> {
  return invoke("add_track_to_playlist", {
    playlistId: params.playlistId,
    path: params.path,
    title: params.title,
    artist: params.artist,
    cover: params.cover,
  });
}

export async function removeTrackFromPlaylist(trackId: number): Promise<void> {
  return invoke("remove_track_from_playlist", { trackId });
}

export async function setPlaylistCover(id: number, cover: string | null): Promise<void> {
  return invoke("set_playlist_cover", { id, cover });
}

/** 按传入顺序保存歌单曲目排序 */
export async function reorderPlaylistTracks(
  playlistId: number,
  paths: string[],
): Promise<void> {
  return invoke("reorder_playlist_tracks", { playlistId, paths });
}

// ---------------- 网易云音乐 ----------------

export async function grabNeteaseLogin(): Promise<NeLogin> {
  return invoke("grab_netease_login");
}

export async function searchNetease(params: {
  musicU: string;
  keyword: string;
  limit: number;
  offset: number;
}): Promise<{ songs: Song[]; total: number }> {
  return invoke("search_netease", {
    musicU: params.musicU,
    keyword: params.keyword,
    limit: params.limit,
    offset: params.offset,
  });
}

export async function listNeteasePlaylists(
  musicU: string,
  uid: number,
): Promise<NePlaylist[]> {
  return invoke("list_netease_playlists", { musicU, uid });
}

export async function importNeteasePlaylist(params: {
  playlistId: string;
  coverUrl: string;
  musicU: string;
  outputDir: string;
  quality: number;
}): Promise<ImportResult> {
  return invoke("import_netease_playlist", {
    playlistId: params.playlistId,
    coverUrl: params.coverUrl,
    musicU: params.musicU,
    outputDir: params.outputDir,
    quality: params.quality,
  });
}

export async function downloadNetease(params: {
  taskId: string;
  id: string;
  songName: string;
  singer: string;
  coverUrl: string;
  quality: number;
  outputDir: string;
  saveCover: boolean;
  musicU: string;
}): Promise<UnlockResult> {
  return invoke("download_netease", {
    taskId: params.taskId,
    id: params.id,
    songName: params.songName,
    singer: params.singer,
    coverUrl: params.coverUrl,
    quality: params.quality,
    outputDir: params.outputDir,
    saveCover: params.saveCover,
    musicU: params.musicU,
  });
}

// ---------------- QQ 音乐歌单导入 ----------------

export async function listQqPlaylists(
  authst: string,
  uin: string,
): Promise<QqPlaylist[]> {
  return invoke("list_qq_playlists", { authst, uin });
}

export async function importQqPlaylist(params: {
  qqId: string;
  coverUrl: string;
  authst: string;
  uin: string;
  outputDir: string;
  quality: number;
}): Promise<ImportResult> {
  return invoke("import_qq_playlist", {
    qqId: params.qqId,
    coverUrl: params.coverUrl,
    authst: params.authst,
    uin: params.uin,
    outputDir: params.outputDir,
    quality: params.quality,
  });
}

export async function downloadPlaylistTracks(params: {
  playlistId: number;
  quality: number;
  authst: string;
  uin: string;
  outputDir: string;
  saveCover: boolean;
  musicU?: string;
  neteaseQuality?: number;
}): Promise<BatchSummary> {
  return invoke("download_playlist_tracks", {
    playlistId: params.playlistId,
    quality: params.quality,
    authst: params.authst,
    uin: params.uin,
    outputDir: params.outputDir,
    saveCover: params.saveCover,
    musicU: params.musicU ?? "",
    neteaseQuality: params.neteaseQuality ?? 1,
  });
}

export async function markPlaylistTrackDownloaded(p: {
  playlistId: number;
  songmid: string;
  path: string;
  cover: string | null;
  lyric: string | null;
  format: string;
  size: number;
}): Promise<void> {
  return invoke("mark_playlist_track_downloaded", {
    playlistId: p.playlistId,
    songmid: p.songmid,
    path: p.path,
    cover: p.cover,
    lyric: p.lyric,
    format: p.format,
    size: p.size,
  });
}

/** 重复歌曲检测 (同一首歌不同音质/格式) */
export interface DupFile {
  path: string;
  size: number;
  fmt: string;
}
export interface DupGroup {
  title: string;
  files: DupFile[];
}

export async function findDuplicateTracks(): Promise<DupGroup[]> {
  return invoke("find_duplicate_tracks");
}

export async function cleanupDuplicateTracks(): Promise<string> {
  return invoke("cleanup_duplicate_tracks");
}

/** 下载目录整体迁移 */
export async function migrateOutputDir(from: string, to: string): Promise<string> {
  return invoke("migrate_output_dir", { from, to });
}

/** 歌单列表拖拽排序 */
export async function reorderPlaylists(ids: number[]): Promise<void> {
  return invoke("reorder_playlists", { ids });
}

/** 按传入顺序保存本地音乐排序 */
/** 在系统文件管理器里打开目录 */
export async function openFolder(path: string): Promise<void> {
  return invoke("open_folder", { path });
}

export async function reorderLocalTracks(paths: string[]): Promise<void> {
  return invoke("reorder_local_tracks", { paths });
}
