// 本地记忆: 播放进度 / 最近播放 / 搜索历史 (都存在 localStorage, 不需要后端)
import type { PlayerTrack } from "./player";

const P_KEY = "youzi.progress.map";
const R_KEY = "youzi.recent";
const S_KEY = "youzi.search.history";

const MAX_PROGRESS = 300;
const MAX_RECENT = 60;
const MAX_SEARCH = 16;

function readJson<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

function writeJson(key: string, v: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(v));
  } catch {
    /* ignore (容量/隐私模式) */
  }
}

// ---------------- 播放进度 ----------------

type ProgressMap = Record<string, { t: number; at: number }>;

/** 记录某首的播放位置 (秒) */
export function saveProgress(key: string, t: number) {
  if (!key || !Number.isFinite(t) || t < 0) return;
  const m = readJson<ProgressMap>(P_KEY, {});
  m[key] = { t, at: Date.now() };
  const keys = Object.keys(m);
  if (keys.length > MAX_PROGRESS) {
    keys
      .sort((a, b) => m[a].at - m[b].at)
      .slice(0, keys.length - MAX_PROGRESS)
      .forEach((k) => delete m[k]);
  }
  writeJson(P_KEY, m);
}

/** 读上次位置 (不足 5 秒的不返回, 认为是"刚开始就关了") */
export function getProgress(key: string): number {
  const m = readJson<ProgressMap>(P_KEY, {});
  const v = m[key];
  return v && v.t > 5 ? v.t : 0;
}

/** 清掉某首的进度 (播完后/不想续播) */
export function clearProgress(key: string) {
  const m = readJson<ProgressMap>(P_KEY, {});
  if (m[key]) {
    delete m[key];
    writeJson(P_KEY, m);
  }
}

// ---------------- 最近播放 ----------------

export interface RecentItem {
  key: string;
  title: string;
  artist: string;
  cover: string | null;
  src: string;
  lyricPath: string | null;
  at: number;
}

/** 记录一次播放 (同曲会上移到最前) */
export function pushRecent(t: RecentItem) {
  if (!t.key || !t.src) return;
  const list = readJson<RecentItem[]>(R_KEY, []);
  const next = [
    { ...t, at: Date.now() },
    ...list.filter((x) => x.key !== t.key),
  ].slice(0, MAX_RECENT);
  writeJson(R_KEY, next);
}

export function getRecent(): RecentItem[] {
  return readJson<RecentItem[]>(R_KEY, []);
}

export function clearRecent() {
  writeJson(R_KEY, []);
}

/** 最近播放 -> 播放器曲目 */
export function recentToTrack(r: RecentItem): PlayerTrack {
  return {
    key: r.key,
    title: r.title,
    artist: r.artist,
    cover: r.cover ?? undefined,
    src: r.src,
    lyricPath: r.lyricPath ?? undefined,
  };
}

// ---------------- 搜索历史 ----------------

export function getSearchHistory(): string[] {
  return readJson<string[]>(S_KEY, []);
}

export function pushSearch(word: string) {
  const w = word.trim();
  if (!w) return;
  const list = getSearchHistory();
  const next = [w, ...list.filter((x) => x !== w)].slice(0, MAX_SEARCH);
  writeJson(S_KEY, next);
}

export function removeSearch(word: string) {
  writeJson(
    S_KEY,
    getSearchHistory().filter((x) => x !== word),
  );
}

export function clearSearchHistory() {
  writeJson(S_KEY, []);
}
