// 本地文件 <-> 播放器曲目 转换
import { convertFileSrc } from "@tauri-apps/api/core";
import { splitTrackName, type LocalTrack } from "../types";
import type { PlayerTrack } from "./player";

/** 本地音频文件 -> 播放器曲目 */
export function localToPlayer(t: LocalTrack): PlayerTrack {
  const { title, artist } = splitTrackName(t.name);
  return {
    key: t.path,
    title,
    artist,
    cover: t.cover ?? undefined,
    lyricPath: t.lyric ?? undefined,
    src: convertFileSrc(t.path),
  };
}

/** 下载结果路径 -> 播放器曲目 */
export function pathToPlayer(
  path: string,
  cover?: string | null,
  fallbackTitle?: string,
  fallbackArtist?: string,
  lyricPath?: string | null,
): PlayerTrack {
  // 未显式传歌词时, 按同目录同名 .lrc 推断
  const inferredLyric = lyricPath ?? path.replace(/\.[^.\\/]+$/, ".lrc");
  const fileName = path.split(/[\\/]/).pop() || fallbackTitle || "未知";
  const stem = fileName.replace(/\.[^.]+$/, "");
  const parsed = splitTrackName(stem);
  return {
    key: path,
    title: parsed.title || fallbackTitle || stem,
    artist: parsed.artist || fallbackArtist || "",
    cover: cover ?? undefined,
    lyricPath: inferredLyric || undefined,
    src: convertFileSrc(path),
  };
}
