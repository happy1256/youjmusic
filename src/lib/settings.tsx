// 全局设置: 输出目录 / 是否保存封面, 与后端持久化同步
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useState,
} from "react";
import { getSettings, saveSettings } from "./api";
import type { Settings } from "../types";

interface SettingsCtx {
  settings: Settings;
  ready: boolean;
  update: (patch: Partial<Settings>) => Promise<void>;
  reload: () => Promise<void>;
}

const DEFAULTS: Settings = {
  output_dir: "",
  save_cover: true,
  quality: 1,
  netease_quality: 1,
  background_image: "",
  background_fade: 0,
  background_dim: 0,
  background_ink: -1,
  max_concurrent: 5,
};

const Ctx = createContext<SettingsCtx | null>(null);

export function useSettings(): SettingsCtx {
  const c = useContext(Ctx);
  if (!c) throw new Error("useSettings 必须在 SettingsProvider 内使用");
  return c;
}

export function SettingsProvider({ children }: { children: React.ReactNode }) {
  const [settings, setSettings] = useState<Settings>(DEFAULTS);
  const [ready, setReady] = useState(false);

  const reload = useCallback(async () => {
    try {
      const s = await getSettings();
      setSettings(s);
    } catch {
      // 后端不可用时保持默认, 不阻断界面
    } finally {
      setReady(true);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  const update = useCallback(
    async (patch: Partial<Settings>) => {
      const next = { ...settings, ...patch };
      setSettings(next);
      try {
        await saveSettings(next);
      } catch {
        // 保存失败也先保持乐观更新, 下次启动会回读
      }
    },
    [settings],
  );

  return (
    <Ctx.Provider value={{ settings, ready, update, reload }}>
      {children}
    </Ctx.Provider>
  );
}
