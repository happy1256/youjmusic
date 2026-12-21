// 本地记忆: 播放进度 / 最近播放 / 搜索历史 (都存在 localStorage, 不需要后端)
import type { PlayerTrack } from "./player";

const R_KEY = "youzi.recent";
const S_KEY = "youzi.search.history";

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

// ---------------- 播放进度 (只在退出软件时保存一条"上次没播完"的续播点) ----------------

const RESUME_KEY = "youzi.resume.v1";

export interface ResumeState {
  /** 曲目 key */
  key: string;
  /** 退出时播放到的秒数 */
  t: number;
  at: number;
}

/** 退出软件时保存当前歌曲的播放进度 (覆盖旧记录, 只为上次没播完的那首保留) */
export function saveResume(key: string, t: number) {
  if (!key || !Number.isFinite(t) || t <= 0) return;
  writeJson(RESUME_KEY, { key, t, at: Date.now() } satisfies ResumeState);
}

/** 读取上次退出时未播完歌曲的续播点 */
export function getResume(): ResumeState | null {
  const r = readJson<ResumeState | null>(RESUME_KEY, null);
  if (!r || typeof r.key !== "string" || !Number.isFinite(r.t)) return null;
  return r;
}

/** 续播点只生效一次: 那首歌恢复播放过 / 播完后清掉 */
export function clearResume() {
  try {
    localStorage.removeItem(RESUME_KEY);
  } catch {
    /* ignore */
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
