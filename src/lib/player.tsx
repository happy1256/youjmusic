// 全局播放器: 单一 audio 实例 + 队列 + 播放页开关
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  clearResume,
  getResume,
  pushRecent,
  saveResume,
  type ResumeState,
} from "./history";

/** 是否运行在 Tauri 桌面环境 (浏览器预览时跳过桌面 API) */
function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export type PlayMode = "order" | "shuffle" | "repeat";

export interface PlayerTrack {
  key: string;
  title: string;
  artist: string;
  album?: string;
  cover?: string;
  /** 同名歌词文件绝对路径 (.lrc), 没有则不展示歌词 */
  lyricPath?: string;
  /** 已转换好的可播放地址 (convertFileSrc 后的 file:// 或 http URL) */
  src: string;
}

/** 洗牌: first 指定的曲目放在最前 (随机模式下当前曲保持第一) */
function shuffled<T>(arr: T[], first?: T): T[] {
  const rest = [...arr];
  if (first !== undefined) {
    const i = rest.indexOf(first);
    if (i >= 0) rest.splice(i, 1);
  }
  for (let i = rest.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [rest[i], rest[j]] = [rest[j], rest[i]];
  }
  return first !== undefined ? [first, ...rest] : rest;
}

interface PlayerCtx {
  current: PlayerTrack | null;
  queue: PlayerTrack[];
  index: number;
  playing: boolean;
  progress: number;
  duration: number;
  volume: number;
  expanded: boolean;
  loading: boolean;
  /** 播放模式: 顺序 / 随机 / 单曲循环 */
  mode: PlayMode;
  setMode: (m: PlayMode) => void;
  cycleMode: () => void;
  /** 把某首插到当前曲目之后 ("下一首播放") */
  playNext: (t: PlayerTrack) => void;
  /** 直接跳到队列第 n 首 */
  jumpTo: (n: number) => void;
  /** 从队列移除第 n 首 */
  removeFromQueue: (n: number) => void;
  /** 队列内拖动排序 */
  moveInQueue: (from: number, to: number) => void;
  /** 清空队列并停止播放 */
  clearQueue: () => void;
  /** 列表重排后同步队列顺序 (当前曲目不在新队列里则不动) */
  syncQueue: (q: PlayerTrack[]) => void;
  /** 操作提示 (自动消失), 空串表示不显示 */
  notice: string;
  clearNotice: () => void;
  /** 音频加载/播放失败的原因, 空串表示正常 */
  error: string;
  play: (t: PlayerTrack, queue?: PlayerTrack[]) => void;
  toggle: () => void;
  next: () => void;
  prev: () => void;
  seek: (t: number) => void;
  setVolume: (v: number) => void;
  setExpanded: (v: boolean) => void;
}

const Ctx = createContext<PlayerCtx | null>(null);

export function usePlayer(): PlayerCtx {
  const c = useContext(Ctx);
  if (!c) throw new Error("usePlayer 必须在 PlayerProvider 内使用");
  return c;
}

export function PlayerProvider({ children }: { children: React.ReactNode }) {
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const [current, setCurrent] = useState<PlayerTrack | null>(null);
  const [queue, setQueue] = useState<PlayerTrack[]>([]);
  const [index, setIndex] = useState(-1);
  const [playing, setPlaying] = useState(false);
  const [progress, setProgress] = useState(0);
  const [duration, setDuration] = useState(0);
  const [volume, setVolumeState] = useState(0.8);
  const [expanded, setExpanded] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  // 操作提示 2.2 秒后自动消失
  useEffect(() => {
    if (!notice) return;
    const id = setTimeout(() => setNotice(""), 2200);
    return () => clearTimeout(id);
  }, [notice]);

  const clearNotice = useCallback(() => setNotice(""), []);

  const [mode, setModeState] = useState<PlayMode>(() => {
    try {
      const v = localStorage.getItem("youzi.playmode");
      if (v === "order" || v === "shuffle" || v === "repeat") return v;
    } catch {
      /* ignore */
    }
    return "order";
  });

  // 供事件回调读取最新队列/下标, 避免闭包捕获旧值
  const queueRef = useRef<PlayerTrack[]>([]);
  /** 进入随机模式前的原队列, 切回顺序时恢复 */
  const origQueueRef = useRef<PlayerTrack[]>([]);
  const indexRef = useRef(-1);
  const currentRef = useRef<PlayerTrack | null>(null);
  useEffect(() => {
    currentRef.current = current;
  }, [current]);

  const modeRef = useRef<PlayMode>(mode);
  useEffect(() => {
    modeRef.current = mode;
    try {
      localStorage.setItem("youzi.playmode", mode);
    } catch {
      /* ignore */
    }
  }, [mode]);
  useEffect(() => {
    queueRef.current = queue;
  }, [queue]);
  useEffect(() => {
    indexRef.current = index;
  }, [index]);

  // 上次退出软件时保留的续播点 (只给那一首歌恢复一次)
  const resumeRef = useRef<ResumeState | null | undefined>(undefined);
  if (resumeRef.current === undefined) resumeRef.current = getResume();

  /** 只在退出软件时调用: 把当前歌曲播放到的位置写进续播点 */
  const saveCurrentResume = useCallback(() => {
    const cur = currentRef.current;
    const a = audioRef.current;
    if (!cur || !a) return;
    const t = a.currentTime || 0;
    const d = Number.isFinite(a.duration) ? a.duration : 0;
    if (d > 0 && t > 1 && t < d - 1) {
      saveResume(cur.key, t);
    } else if (d > 0 && t >= d - 1) {
      // 已经播完: 清掉旧续播点
      clearResume();
    }
  }, []);

  // 退出软件 (托盘「退出」/ 窗口关闭) 时保存进度
  useEffect(() => {
    const onUnload = () => saveCurrentResume();
    window.addEventListener("beforeunload", onUnload);
    let un: (() => void) | undefined;
    let dead = false;
    if (inTauri()) {
      listen("app-quit-requested", () => {
        saveCurrentResume();
        void invoke("quit_app").catch(() => {});
      })
        .then((f) => {
          if (dead) f();
          else un = f;
        })
        .catch(() => {});
    }
    return () => {
      dead = true;
      window.removeEventListener("beforeunload", onUnload);
      un?.();
    };
  }, [saveCurrentResume]);

  // 初始化 audio 元素与事件
  useEffect(() => {
    const a = new Audio();
    a.volume = 0.8;
    a.preload = "metadata";
    audioRef.current = a;

    // 播放中不再逐首写进度缓存: 切歌/来回切都从头播放,
    // 只有退出软件时才把当前歌曲进度存成一条续播点 (见 saveCurrentResume)
    const onTime = () => {
      setProgress(a.currentTime || 0);
    };
    const onMeta = () => {
      const d = Number.isFinite(a.duration) ? a.duration : 0;
      setDuration(d);
      setLoading(false);
      // 仅当这首歌就是上次退出时没播完的那首, 才恢复一次进度; 其它歌曲一律从头播放
      const cur = currentRef.current;
      const r = resumeRef.current;
      if (cur && r && r.key === cur.key && d > 20) {
        if (r.t > 5 && r.t < d - 5) {
          a.currentTime = r.t;
          setProgress(r.t);
        }
        // 续播点只生效一次, 之后切走再回来就从 0 开始
        resumeRef.current = null;
        clearResume();
      }
    };
    const onPlay = () => {
      setPlaying(true);
      setLoading(false);
      setError("");
      const cur = currentRef.current;
      if (cur) {
        pushRecent({
          key: cur.key,
          title: cur.title,
          artist: cur.artist,
          cover: cur.cover ?? null,
          src: cur.src,
          lyricPath: cur.lyricPath ?? null,
          at: Date.now(),
        });
      }
    };
    const onError = () => {
      setLoading(false);
      setPlaying(false);
      const code = a.error?.code;
      setError(
        code === 4
          ? "无法播放该文件（格式不支持或文件损坏）"
          : "音频加载失败：找不到文件或没有读取权限",
      );
    };
    const onPause = () => setPlaying(false);
    const onWaiting = () => setLoading(true);
    const onPlaying = () => setLoading(false);
    const onEnd = () => {
      const q = queueRef.current;
      const i = indexRef.current;
      const m = modeRef.current;

      // 单曲循环
      if (m === "repeat") {
        a.currentTime = 0;
        void a.play().catch(() => setPlaying(false));
        return;
      }
      if (q.length === 0) return;

      // 随机模式已打乱队列 -> 一律顺着列表播; 播完一轮重新洗牌继续
      const ni = i + 1;
      if (ni >= q.length || ni < 0) {
        if (m === "shuffle" && q.length > 1) {
          const re = shuffled(q);
          setQueue(re);
          setIndex(0);
          setCurrent(re[0]);
          setProgress(0);
          setLoading(true);
          a.src = re[0].src;
          void a.play().catch(() => setPlaying(false));
          return;
        }
        setPlaying(false);
        setProgress(0);
        return;
      }
      const t = q[ni];
      setIndex(ni);
      setCurrent(t);
      setProgress(0);
      setLoading(true);
      a.src = t.src;
      void a.play().catch(() => setPlaying(false));
    };

    a.addEventListener("timeupdate", onTime);
    a.addEventListener("loadedmetadata", onMeta);
    a.addEventListener("play", onPlay);
    a.addEventListener("pause", onPause);
    a.addEventListener("waiting", onWaiting);
    a.addEventListener("playing", onPlaying);
    a.addEventListener("ended", onEnd);
    a.addEventListener("error", onError);
    return () => {
      a.removeEventListener("timeupdate", onTime);
      a.removeEventListener("loadedmetadata", onMeta);
      a.removeEventListener("play", onPlay);
      a.removeEventListener("pause", onPause);
      a.removeEventListener("waiting", onWaiting);
      a.removeEventListener("playing", onPlaying);
      a.removeEventListener("ended", onEnd);
      a.removeEventListener("error", onError);
      a.pause();
      a.src = "";
    };
  }, []);

  const play = useCallback((t: PlayerTrack, q?: PlayerTrack[]) => {
    const a = audioRef.current;
    if (!a) return;
    let list = q && q.length ? q : [t];
    // 随机模式: 队列打乱, 当前曲排第一 -> 播放列表就是实际播放顺序
    if (modeRef.current === "shuffle" && list.length > 1) {
      origQueueRef.current = list;
      list = shuffled(list, t);
    }
    const i = Math.max(0, list.findIndex((x) => x.key === t.key));
    setQueue(list);
    setIndex(i);
    setCurrent(t);
    setProgress(0);
    setDuration(0);
    setLoading(true);
    setError("");
    if (a.src !== t.src) a.src = t.src;
    void a.play().catch(() => {
      setPlaying(false);
      setLoading(false);
    });
  }, []);

  const toggle = useCallback(() => {
    const a = audioRef.current;
    if (!a || !current) return;
    if (a.paused) {
      void a.play().catch(() => setPlaying(false));
    } else {
      a.pause();
    }
  }, [current]);

  const jumpTo = useCallback((ni: number) => {
    const a = audioRef.current;
    if (!a || ni < 0 || ni >= queue.length) return;
    const t = queue[ni];
    setIndex(ni);
    setCurrent(t);
    setProgress(0);
    setLoading(true);
    setError("");
    a.src = t.src;
    void a.play().catch(() => setPlaying(false));
  }, [queue]);

  // 随机模式已在入队时打乱, 前后切换一律按队列顺序 (列表即顺序)
  const next = useCallback(() => jumpTo(index + 1), [jumpTo, index]);

  const prev = useCallback(() => jumpTo(index - 1), [jumpTo, index]);

  /** 下一首播放: 插到当前曲目之后 (已存在则先移除) */
  const playNext = useCallback((t: PlayerTrack) => {
    const prevQ = queueRef.current;
    const curIdx = indexRef.current;

    // 当前没有播放内容 -> 直接播放这首
    if (prevQ.length === 0 || curIdx < 0) {
      play(t, [t]);
      setNotice(`开始播放：${t.title}`);
      return;
    }

    const existing = prevQ.findIndex((x) => x.key === t.key);
    const rest = prevQ.filter((x) => x.key !== t.key);
    let newIdx = curIdx;
    if (existing !== -1 && existing <= curIdx) {
      newIdx = Math.max(0, curIdx - 1);
    }
    const pos = Math.max(0, Math.min(newIdx + 1, rest.length));
    const nextQ = [...rest];
    nextQ.splice(pos, 0, t);

    setQueue(nextQ);
    if (newIdx !== curIdx) setIndex(newIdx);

    // 明确反馈: 是"下一首"还是已经在下一首位
    const alreadyNext = pos === newIdx + 1;
    setNotice(
      alreadyNext
        ? `已设为下一首播放：${t.title}`
        : `已加入播放列表（第 ${pos + 1} 位）：${t.title}`,
    );
  }, [play]);

  /** 从队列移除: 删当前曲目则接着播下一首 */
  const removeFromQueue = useCallback((idx: number) => {
    const q = queueRef.current;
    if (idx < 0 || idx >= q.length) return;
    const cur = indexRef.current;
    const nextQ = q.filter((_, i) => i !== idx);

    if (nextQ.length === 0) {
      const a = audioRef.current;
      a?.pause();
      setQueue([]);
      setIndex(-1);
      setCurrent(null);
      setPlaying(false);
      setProgress(0);
      setDuration(0);
      setError("");
      return;
    }

    if (idx === cur) {
      const ni = Math.min(idx, nextQ.length - 1);
      const t = nextQ[ni];
      setQueue(nextQ);
      setIndex(ni);
      setCurrent(t);
      setProgress(0);
      const a = audioRef.current;
      if (a) {
        setLoading(true);
        setError("");
        a.src = t.src;
        void a.play().catch(() => setPlaying(false));
      }
    } else {
      setQueue(nextQ);
      if (idx < cur) setIndex(cur - 1);
    }
  }, []);

  /** 队列拖动排序: 同步修正当前播放下标 */
  const moveInQueue = useCallback((from: number, to: number) => {
    const q = queueRef.current;
    if (from === to || from < 0 || to < 0 || from >= q.length || to >= q.length) return;
    const nextQ = [...q];
    const [item] = nextQ.splice(from, 1);
    nextQ.splice(to, 0, item);

    const cur = indexRef.current;
    let ni = cur;
    if (cur === from) ni = to;
    else if (from < cur && to >= cur) ni = cur - 1;
    else if (from > cur && to <= cur) ni = cur + 1;

    setQueue(nextQ);
    if (ni !== cur) setIndex(ni);
  }, []);

  /** 列表重排后同步队列: 保持当前播放曲目与播放状态不变 */
  const syncQueue = useCallback((q: PlayerTrack[]) => {
    const cur = currentRef.current;
    if (!cur || q.length === 0) return;
    const i = q.findIndex((x) => x.key === cur.key);
    if (i < 0) return; // 当前曲目不属于这个列表, 不打扰现有队列
    setQueue(q);
    setIndex(i);
  }, []);

  /** 清空队列 */
  const clearQueue = useCallback(() => {
    setNotice("已清空播放列表");
    audioRef.current?.pause();
    setQueue([]);
    setIndex(-1);
    setCurrent(null);
    setPlaying(false);
    setProgress(0);
    setDuration(0);
    setError("");
    setExpanded(false);
  }, []);

  const setMode = useCallback((m: PlayMode) => {
    const prev = modeRef.current;
    if (prev === m) return;
    const q = queueRef.current;
    const cur = currentRef.current;

    if (m === "shuffle" && q.length > 1) {
      // 进入随机: 保留原顺序, 把队列洗成随机后的确定顺序
      origQueueRef.current = q;
      const nq = shuffled(q, cur ?? undefined);
      setQueue(nq);
      if (cur) setIndex(Math.max(0, nq.findIndex((x) => x.key === cur.key)));
    } else if (prev === "shuffle" && origQueueRef.current.length > 1) {
      // 离开随机: 恢复原顺序, 当前曲定位回去
      const orig = origQueueRef.current;
      origQueueRef.current = [];
      setQueue(orig);
      if (cur) {
        const i = orig.findIndex((x) => x.key === cur.key);
        if (i >= 0) setIndex(i);
      }
    }
    setModeState(m);
  }, []);

  const cycleMode = useCallback(() => {
    const m = modeRef.current;
    const nextMode = m === "order" ? "shuffle" : m === "shuffle" ? "repeat" : "order";
    setMode(nextMode);
    setNotice(
      nextMode === "order"
        ? "已切换：顺序播放"
        : nextMode === "shuffle"
          ? "已切换：随机播放（已打乱列表）"
          : "已切换：单曲循环",
    );
  }, [setMode]);

  const seek = useCallback((t: number) => {
    const a = audioRef.current;
    if (!a) return;
    a.currentTime = Math.max(0, t);
    setProgress(t);
  }, []);

  const setVolume = useCallback((v: number) => {
    const a = audioRef.current;
    if (a) a.volume = v;
    setVolumeState(v);
  }, []);

  // 同步播放状态到 Windows 任务栏缩略图工具栏 (上一首/播放暂停/下一首)
  useEffect(() => {
    if (!inTauri()) return;
    const canPrev = !!current && !(index <= 0 && mode === "order");
    const canNext =
      !!current && !(index >= queue.length - 1 && mode === "order");
    void invoke("update_taskbar", {
      title: current?.title ?? "",
      artist: current?.artist ?? "",
      cover: current?.cover ?? "",
      playing,
      canPrev,
      canNext,
    }).catch(() => {});
  }, [current, playing, index, queue.length, mode]);

  // 任务栏缩略图按钮点击 -> 播放器操作
  useEffect(() => {
    if (!inTauri()) return;
    let un: (() => void) | undefined;
    let dead = false;
    listen<string>("taskbar-action", (e) => {
      if (e.payload === "prev") prev();
      else if (e.payload === "next") next();
      else if (e.payload === "toggle") toggle();
    })
      .then((f) => {
        if (dead) f();
        else un = f;
      })
      .catch(() => {});
    return () => {
      dead = true;
      un?.();
    };
  }, [prev, next, toggle]);

  return (
    <Ctx.Provider
      value={{
        current,
        queue,
        index,
        playing,
        progress,
        duration,
        volume,
        expanded,
        loading,
        error,
        mode,
        setMode,
        cycleMode,
        playNext,
        jumpTo,
        removeFromQueue,
        moveInQueue,
        clearQueue,
        syncQueue,
        notice,
        clearNotice,
        play,
        toggle,
        next,
        prev,
        seek,
        setVolume,
        setExpanded,
      }}
    >
      {children}
    </Ctx.Provider>
  );
}
