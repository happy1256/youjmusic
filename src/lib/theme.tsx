// 主题切换: 紫夜(grape) / 青绿(mint), 存 localStorage
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useState,
} from "react";

export type Theme = "grape" | "mint" | "ocean" | "ember" | "day" | "cream";

/** 主题显示名 (切换按钮用) */
export const THEME_NAMES: Record<Theme, string> = {
  grape: "紫夜",
  mint: "青绿",
  ocean: "深海",
  ember: "落日",
  day: "晨光",
  cream: "奶油",
};

// 暗 -> 亮, 切换时跨度明显
const ORDER: Theme[] = ["grape", "mint", "ocean", "ember", "day", "cream"];

/** 供主题选择弹窗使用 */
export const THEMES: { key: Theme; name: string; dark: boolean; desc: string }[] = [
  { key: "grape", name: "紫夜", dark: true, desc: "深紫 + 柚子黄" },
  { key: "mint", name: "青绿", dark: true, desc: "墨绿 + 青绿" },
  { key: "ocean", name: "深海", dark: true, desc: "深蓝 + 亮蓝" },
  { key: "ember", name: "落日", dark: true, desc: "暖棕 + 落日橙" },
  { key: "day", name: "晨光", dark: false, desc: "浅灰紫 + 紫" },
  { key: "cream", name: "奶油", dark: false, desc: "米黄 + 焦糖橙" },
];

export function themeName(t: Theme): string {
  return THEME_NAMES[t];
}

interface ThemeCtx {
  theme: Theme;
  setTheme: (t: Theme) => void;
  toggle: () => void;
}

const KEY = "youzi.theme";
const Ctx = createContext<ThemeCtx | null>(null);

export function useTheme(): ThemeCtx {
  const c = useContext(Ctx);
  if (!c) throw new Error("useTheme 必须在 ThemeProvider 内使用");
  return c;
}

function initial(): Theme {
  try {
    const v = localStorage.getItem(KEY);
    if (ORDER.includes(v as Theme)) return v as Theme;
  } catch {
    /* ignore */
  }
  return "grape";
}

export function ThemeProvider({ children }: { children: React.ReactNode }) {
  const [theme, setThemeState] = useState<Theme>(initial);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem(KEY, theme);
    } catch {
      /* ignore */
    }
  }, [theme]);

  const setTheme = useCallback((t: Theme) => setThemeState(t), []);
  // 四套主题循环切换
  const toggle = useCallback(
    () => setThemeState((t) => ORDER[(ORDER.indexOf(t) + 1) % ORDER.length]),
    [],
  );

  return (
    <Ctx.Provider value={{ theme, setTheme, toggle }}>{children}</Ctx.Provider>
  );
}
