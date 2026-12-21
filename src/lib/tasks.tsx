// 全局下载任务: 任务状态 + 进度事件 + 下载执行 (切视图不中断)
import { createContext, useContext, useEffect, useRef, useState, ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { downloadAndUnlock, downloadNetease } from "./api";
import { useSettings } from "./settings";
import type { Song, UnlockResult } from "../types";

export type TaskStatus = "queued" | "downloading" | "done" | "error";

export interface DownloadTask {
  id: string;
  song: Song;
  singerName: string;
  status: TaskStatus;
  message: string;
  outputPath?: string;
  coverPath?: string;
  lyricPath?: string;
  format?: string;
  /** 已下载字节 */
  downloaded?: number;
  /** 总字节 (0 或 undefined 表示未知) */
  total?: number;
}

export interface DownloadArgs {
  song: Song;
  singerName: string;
  outputDir: string;
  saveCover: boolean;
  authst: string;
  uin: string;
  quality: number;
  /** 网易云登录态 */
  musicU?: string;
  /** 网易云音质档位 */
  neteaseQuality?: number;
  /** 下载完成后的回调 (用于自动播放) */
  onDone?: (r: UnlockResult) => void;
}

interface TaskContextType {
  tasks: DownloadTask[];
  addTask: (song: Song, singerName: string) => string;
  updateTask: (id: string, patch: Partial<DownloadTask>) => void;
  clearDone: () => void;
  startDownload: (args: DownloadArgs) => string;
  activeCount: number;
}

const TaskContext = createContext<TaskContextType | null>(null);

interface ProgressPayload {
  id: string;
  downloaded: number;
  total: number;
}

export function TaskProvider({ children }: { children: ReactNode }) {
  const [tasks, setTasks] = useState<DownloadTask[]>([]);

  // 订阅后端下载进度事件
  useEffect(() => {
    let un: (() => void) | undefined;
    let cancelled = false;

    listen<ProgressPayload>("download-progress", (e) => {
      const { id, downloaded, total } = e.payload;
      setTasks((prev) =>
        prev.map((t) => (t.id === id ? { ...t, downloaded, total } : t)),
      );
    })
      .then((f) => {
        if (cancelled) f();
        else un = f;
      })
      .catch(() => {
        /* 浏览器预览下不可用 */
      });

    return () => {
      cancelled = true;
      un?.();
    };
  }, []);

  function addTask(song: Song, singerName: string): string {
    const id = `${song.mid}-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
    const task: DownloadTask = {
      id,
      song,
      singerName,
      status: "queued",
      message: "排队中",
    };
    setTasks((prev) => [task, ...prev]);
    return id;
  }

  function updateTask(id: string, patch: Partial<DownloadTask>) {
    setTasks((prev) => prev.map((t) => (t.id === id ? { ...t, ...patch } : t)));
  }

  function clearDone() {
    setTasks((prev) => prev.filter((t) => t.status !== "done" && t.status !== "error"));
  }

  // ---- 下载队列: 限制同时下载的任务数, 其余排队 (防止一窝蜂触发风控) ----
  const queueRef = useRef<{ id: string; args: DownloadArgs }[]>([]);
  const activeRef = useRef(0);
  const maxRef = useRef(5);
  const { settings } = useSettings();
  maxRef.current = Math.max(1, Math.min(10, settings.max_concurrent || 5));

  function pump() {
    while (activeRef.current < maxRef.current && queueRef.current.length > 0) {
      const job = queueRef.current.shift();
      if (!job) break;
      activeRef.current += 1;
      void runJob(job.id, job.args).finally(() => {
        activeRef.current -= 1;
        pump();
      });
    }
  }

  async function runJob(id: string, args: DownloadArgs) {
    const {
      song,
      singerName,
      outputDir,
      saveCover,
      authst,
      uin,
      quality,
      musicU,
      neteaseQuality,
      onDone,
    } = args;
    const isNe = song.source === "netease";

    updateTask(id, { status: "downloading", message: "下载中…", downloaded: 0 });
    try {
      const r = isNe
        ? await downloadNetease({
            taskId: id,
            id: song.mid,
            songName: song.name,
            singer: singerName,
            coverUrl: song.cover_url ?? "",
            quality: neteaseQuality ?? 1,
            outputDir,
            saveCover,
            musicU: musicU ?? "",
          })
        : await downloadAndUnlock({
            taskId: id,
            songmid: song.mid,
            mediaMid: song.file.media_mid,
            songName: song.name,
            singerName,
            albumMid: song.album.mid,
            saveCover,
            outputDir,
            authst,
            uin,
            quality,
          });
      const extras = [
        r.cover_path ? "封面" : "",
        r.lyric_path ? "歌词" : "",
      ].filter(Boolean);
      updateTask(id, {
        status: "done",
        message: `已保存 ${r.format}${
          extras.length ? " + " + extras.join(" + ") : ""
        }`,
        outputPath: r.output_path,
        coverPath: r.cover_path,
        lyricPath: r.lyric_path,
        format: r.format,
      });
      onDone?.(r);
    } catch (e) {
      updateTask(id, { status: "error", message: String(e) });
    }
  }

  /** 入队: 立即返回 taskId, 真正下载由 pump() 按并发上限调度 */
  function startDownload(args: DownloadArgs): string {
    const id = addTask(args.song, args.singerName);
    queueRef.current.push({ id, args });
    updateTask(id, {
      status: "queued",
      message:
        queueRef.current.length > 1
          ? `排队中 (前面 ${queueRef.current.length - 1} 个)`
          : "准备下载…",
    });
    pump();
    return id;
  }

  const activeCount = tasks.filter(
    (t) => t.status === "queued" || t.status === "downloading",
  ).length;

  return (
    <TaskContext.Provider
      value={{ tasks, addTask, updateTask, clearDone, startDownload, activeCount }}
    >
      {children}
    </TaskContext.Provider>
  );
}

export function useTasks() {
  const ctx = useContext(TaskContext);
  if (!ctx) throw new Error("useTasks must be used within TaskProvider");
  return ctx;
}
