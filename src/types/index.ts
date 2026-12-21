// 类型定义 (与 Rust 后端对应)

export interface Singer {
  mid: string;
  name: string;
}

export interface Album {
  mid: string;
  name: string;
  pmid: string;
}

export interface SongFile {
  media_mid: string;
  size_flac: number;
  size_320mp3: number;
  size_192ogg: number;
  size_128mp3: number;
}

export interface Song {
  mid: string;
  /** 来源: qq | netease */
  source?: string;
  /** 直链封面 (网易云) */
  cover_url?: string;
  name: string;
  subtitle: string;
  interval: number; // 秒
  singer: Singer[];
  album: Album;
  file: SongFile;
}

export interface SearchResult {
  sum: number;
  nextpage: number;
  curpage: number;
  songs: Song[];
}

export interface LoginState {
  authst: string;
  uin: string;
  found: boolean;
  /** 是否会员 (内存标志) */
  vip?: boolean;
  message: string;
}

export interface UnlockResult {
  success: boolean;
  output_path: string;
  format: string;
  /** 实际音质档位名, 如「无损 FLAC」 */
  quality: string;
  /** 所选音质不可用时是否自动降级 */
  downgraded: boolean;
  /** 落盘文件大小 (字节) */
  size: number;
  cover_path: string;
  lyric_path: string;
  message: string;
}

export interface Settings {
  output_dir: string;
  save_cover: boolean;
  /** QQ 默认音质: 0=无损FLAC 1=320k OGG 2=192k OGG */
  quality: number;
  /** 网易云默认音质: 0=标准 1=极高 2=无损 3=高解析度无损 4=高清臻音 */
  netease_quality: number;
  /** 界面背景图片路径 (空 = 不用) */
  background_image: string;
  /** 背景遮罩浓度 0-100 (越大越清晰) */
  background_fade: number;
  /** 背景图额外压暗 0-85 (亮图看不清文字时调高) */
  background_dim: number;
  /** 背景图上的文字明暗 0-100 (100 白字 / 0 深色字) */
  background_ink: number;
  /** 同时下载的任务数上限 (1-10, 默认 5), 太高容易被风控 */
  max_concurrent: number;
}

/** 网易云登录态 */
export interface NeLogin {
  found: boolean;
  nickname: string;
  user_id: number;
  /** 0 无VIP / 110 黑胶VIP */
  vip_type: number;
  music_u: string;
  message: string;
}

/** 音源 */
export type Source = "qq" | "netease";

export interface LocalTrack {
  path: string;
  name: string;
  size: number;
  ext: string;
  cover: string | null;
  lyric: string | null;
  /** 来源: qq | netease */
  source: string;
}

export interface Playlist {
  id: number;
  name: string;
  track_count: number;
  created_at: number;
  cover: string | null;
  /** 来源: qq | netease | mixed */
  source: string;
}

export interface PlaylistTrack {
  id: number;
  playlist_id: number;
  /** 未下载时为占位 qq:<songmid> */
  path: string;
  title: string;
  artist: string;
  cover: string | null;
  added_at: number;
  downloaded: boolean;
  songmid: string | null;
  media_mid: string | null;
  album_mid: string | null;
  /** 本地歌词路径 (已下载且有歌词时) */
  lyric: string | null;
  /** 来源: qq | netease */
  source: string;
  /** 音频格式 flac/ogg/mp3 */
  format: string | null;
  /** 文件大小 (0 表示未下载/未知) */
  size: number;
}

/** QQ 音乐歌单 (导入用) */
export interface QqPlaylist {
  id: string;
  name: string;
  cover: string;
  song_count: number;
  /** created=自建 fav=收藏 */
  kind: string;
}

export interface NePlaylist {
  id: string;
  name: string;
  cover: string;
  song_count: number;
  /** created | fav */
  kind: string;
}

export interface ImportResult {
  playlist_id: number;
  name: string;
  total: number;
  covers_saved: number;
  cover_path: string;
}

export interface BatchSummary {
  total: number;
  ok: number;
  failed: number;
  errors: string[];
}

// 封面图 URL
// 注意: QQ 音乐封面只支持 150 / 300 / 500 / 800 四种尺寸, 其它尺寸返回 404
export function albumCoverUrl(albumMid: string, size = 300): string {
  if (!albumMid) return "";
  const ok = [150, 300, 500, 800].includes(size) ? size : 300;
  return `https://y.qq.com/music/photo_new/T002R${ok}x${ok}M000${albumMid}.jpg`;
}

// 歌手图 URL
export function singerAvatarUrl(singerMid: string, size = 300): string {
  if (!singerMid) return "";
  return `https://y.qq.com/music/photo_new/T001R${size}x${size}M000${singerMid}.jpg`;
}

// 时长格式化
export function formatDuration(seconds: number): string {
  if (!seconds || seconds <= 0) return "--:--";
  const m = Math.floor(seconds / 60);
  const s = Math.floor(seconds % 60);
  return `${m}:${s.toString().padStart(2, "0")}`;
}

// 字节格式化
export function formatSize(bytes: number): string {
  if (!bytes || bytes <= 0) return "-";
  if (bytes > 1048576) return `${(bytes / 1048576).toFixed(1)} MB`;
  if (bytes > 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${bytes} B`;
}

// 从 "歌手 - 歌名" 形式的文件名拆出歌手与歌名
export function splitTrackName(name: string): { title: string; artist: string } {
  const idx = name.indexOf(" - ");
  if (idx > 0) {
    return { artist: name.slice(0, idx).trim(), title: name.slice(idx + 3).trim() };
  }
  return { title: name, artist: "" };
}
