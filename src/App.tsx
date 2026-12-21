import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { grabLoginState, grabNeteaseLogin } from "./lib/api";
import type { LoginState, NeLogin } from "./types";
import { SearchView } from "./components/SearchView";
import { DownloadView } from "./components/DownloadView";
import { LibraryView } from "./components/LibraryView";
import { RecentView } from "./components/RecentView";
import { PlaylistView } from "./components/PlaylistView";
import { SettingsView } from "./components/SettingsView";
import { PlayerBar, PlayerView } from "./components/Player";
import { TaskProvider, useTasks } from "./lib/tasks";
import { SettingsProvider } from "./lib/settings";
import { PlayerProvider, usePlayer } from "./lib/player";
import { SearchProvider, useSearch } from "./lib/search";
import { Spinner } from "./lib/ui";
import { ThemeProvider, themeName, useTheme } from "./lib/theme";
import { ThemePicker } from "./components/ThemePicker";
import { useSettings } from "./lib/settings";
import { convertFileSrc } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { openUrl } from "@tauri-apps/plugin-opener";
import "./styles/app.css";
import logoUrl from "./assets/logo.png";

type View = "search" | "recent" | "library" | "playlist" | "download" | "settings";

/** 两个 hex 按 t(0..1) 插值 -> [r,g,b] */
function mixHex(a: string, b: string, t: number): [number, number, number] {
  const pa = a.match(/\w\w/g)?.map((h) => parseInt(h, 16)) ?? [0, 0, 0];
  const pb = b.match(/\w\w/g)?.map((h) => parseInt(h, 16)) ?? [255, 255, 255];
  return [
    Math.round(pa[0] + (pb[0] - pa[0]) * t),
    Math.round(pa[1] + (pb[1] - pa[1]) * t),
    Math.round(pa[2] + (pb[2] - pa[2]) * t),
  ];
}

const CACHE_QQ = "youzi.login.qq";
const CACHE_NE = "youzi.login.ne";
/** 登录态缓存有效期: 30 分钟, 超过必定失效并清除 */
const LOGIN_TTL = 30 * 60 * 1000;

interface CacheStatus<T> {
  state: T | null;
  /** 曾缓存过但已过期(或旧格式无时间)并被清除 */
  expired: boolean;
}

function readCache<T>(key: string): CacheStatus<T> {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return { state: null, expired: false };
    const parsed = JSON.parse(raw) as { state?: T; at?: number } | T;
    if (
      parsed &&
      typeof parsed === "object" &&
      "state" in parsed &&
      typeof (parsed as { at?: unknown }).at === "number"
    ) {
      const c = parsed as { state: T; at: number };
      if (Date.now() - c.at <= LOGIN_TTL) {
        return { state: c.state, expired: false };
      }
    }
    // 过期或旧格式 (没有时间戳): 清除, 视为失效
    localStorage.removeItem(key);
    return { state: null, expired: true };
  } catch {
    try {
      localStorage.removeItem(key);
    } catch {
      /* ignore */
    }
    return { state: null, expired: true };
  }
}

function saveCache(key: string, v: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify({ state: v, at: Date.now() }));
  } catch {
    /* ignore */
  }
}

// 启动时立即判定一次: 有效直接复用, 过期已在上面的 readCache 里清除
const INIT_QQ = readCache<LoginState>(CACHE_QQ);
const INIT_NE = readCache<NeLogin>(CACHE_NE);

const GITHUB_URL = "https://github.com/happy1256/youjmusic";

/** 打开项目 GitHub 主页 */
async function openGithub() {
  try {
    await openUrl(GITHUB_URL);
  } catch {
    window.open(GITHUB_URL, "_blank");
  }
}

const NAV: { key: View; label: string; icon: string }[] = [
  { key: "search", label: "搜索下载", icon: "🔍" },
  { key: "recent", label: "最近播放", icon: "🕘" },
  { key: "library", label: "本地音乐", icon: "🎵" },
  { key: "playlist", label: "我的歌单", icon: "🎶" },
  { key: "download", label: "下载队列", icon: "⬇" },
  { key: "settings", label: "设置", icon: "⚙" },
];

function Shell() {
  const [view, setView] = useState<View>("search");
  // 启动先用有效缓存(<30 分钟), 失效则显示登录失效并自动检测一次
  const [login, setLogin] = useState<LoginState | null>(INIT_QQ.state);
  const [loginExpired, setLoginExpired] = useState(INIT_QQ.expired);
  const [loginError, setLoginError] = useState("");
  const [loginLoading, setLoginLoading] = useState(false);
  const [loginStale, setLoginStale] = useState(false);
  const loginBusy = useRef(false);
  const [ne, setNe] = useState<NeLogin | null>(INIT_NE.state);
  const [neExpired, setNeExpired] = useState(INIT_NE.expired);
  const [neLoading, setNeLoading] = useState(false);
  const [neStale, setNeStale] = useState(false);
  const neBusy = useRef(false);
  const { activeCount } = useTasks();
  const { theme } = useTheme();
  const { settings, update } = useSettings();
  const [themeOpen, setThemeOpen] = useState(false);

  // 切主题时把文字明暗重置为该主题推荐值 (之后用户仍可手动微调)
  useEffect(() => {
    const auto = theme === "day" || theme === "cream" ? 0 : 100;
    if ((settings.background_ink ?? -1) !== auto) {
      void update({ background_ink: auto });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [theme]);

  // 下载时后端发现缓存的 QQ 登录态失效 (104003), 自动从内存刷新后通知这里同步状态与缓存
  useEffect(() => {
    let un: (() => void) | undefined;
    let dead = false;
    listen<{ authst: string; uin: string; vip: boolean }>(
      "qq-login-refreshed",
      (e) => {
        const d = e.payload;
        const next: LoginState = {
          found: true,
          authst: d.authst,
          uin: d.uin,
          vip: d.vip,
          message: "已自动刷新登录态",
        };
        setLogin(next);
        setLoginExpired(false);
        saveCache(CACHE_QQ, next);
        setLoginStale(false);
        setLoginError("");
      },
    )
      .then((f) => {
        if (dead) f();
        else un = f;
      })
      .catch(() => {});
    return () => {
      dead = true;
      un?.();
    };
  }, []);

  // 窗口标题栏跟随主题明暗 (Windows 标题栏颜色)
  useEffect(() => {
    const dark = !["day", "cream"].includes(theme);
    void getCurrentWindow()
      .setTheme(dark ? "dark" : "light")
      .catch(() => {});
  }, [theme]);

  // 背景图: 本地路径 -> asset 协议
  const bgUrl = (() => {
    const p = settings.background_image?.trim();
    if (!p) return "";
    try {
      return convertFileSrc(p);
    } catch {
      return "";
    }
  })();
  const bgScrim = Math.max(0, Math.min(100, settings.background_fade ?? 72)) / 100;
  // 背景压暗: 降低图片亮度 (不染色)
  const bgDim = Math.max(0, Math.min(85, settings.background_dim ?? 0)) / 100;
  // 文字明暗: 100=白字(暗背景), 0=深色字(亮背景); 与压暗独立
  // 文字明暗: 手动可调, 但每次切主题都重置为该主题推荐值 (晨光/奶油=0 深字, 其余=100 白字)
  const autoInk = theme === "day" || theme === "cream" ? 0 : 100;
  const inkVal = Math.max(0, Math.min(100, settings.background_ink ?? autoInk));
  const inkT = inkVal / 100;
  const [ir, ig, ib] = mixHex("#120e1c", "#ffffff", inkT);
  const inkVars: Record<string, string> = {
    "--text": `rgba(${ir},${ig},${ib},0.97)`,
    "--text-2": `rgba(${ir},${ig},${ib},0.76)`,
    "--text-3": `rgba(${ir},${ig},${ib},0.58)`,
    "--ts": inkT > 0.62 ? "rgba(0,0,0,.45)" : "rgba(255,255,255,.75)",
  };
  const search = useSearch();

  function go(v: View) {
    if (view === "search" && v !== "search") search.clear();
    setView(v);
  }

  async function refreshLogin() {
    if (loginBusy.current) return;
    loginBusy.current = true;
    setLoginLoading(true);
    setLoginError("");
    try {
      const state = await grabLoginState();
      if (state.found) {
        setLogin(state);
        setLoginExpired(false);
        setLoginStale(false);
        saveCache(CACHE_QQ, state);
        setLoginError("");
      } else {
        // 扫描失败: 若缓存里还有未过期的可用登录态就继续用 (仅 30 分钟内有效)
        setLogin((prev) => {
          if (prev?.found) {
            setLoginStale(true);
            return prev;
          }
          saveCache(CACHE_QQ, state);
          return state;
        });
        setLoginError(state.message);
      }
    } catch (e) {
      const msg = String(e);
      setLoginError(
        msg.includes("invoke") || msg.includes("undefined")
          ? "请通过 柚见音乐（youjmusic）桌面程序启动"
          : msg,
      );
    } finally {
      loginBusy.current = false;
      setLoginLoading(false);
    }
  }

  async function refreshNetease() {
    if (neBusy.current) return;
    neBusy.current = true;
    setNeLoading(true);
    try {
      const state = await grabNeteaseLogin();
      if (state.found) {
        setNe(state);
        setNeExpired(false);
        setNeStale(false);
        saveCache(CACHE_NE, state);
      } else {
        setNe((prev) => {
          if (prev?.found) {
            setNeStale(true);
            return prev;
          }
          saveCache(CACHE_NE, state);
          return state;
        });
      }
    } catch (e) {
      setNe((prev) => {
        if (prev?.found) {
          setNeStale(true);
          return prev;
        }
        return {
          found: false,
          nickname: "",
          user_id: 0,
          vip_type: 0,
          music_u: "",
          message: String(e),
        };
      });
    } finally {
      neBusy.current = false;
      setNeLoading(false);
    }
  }

  // 启动检查: 缓存未满 30 分钟且有效 -> 直接继续用; 失效/没有 -> 显示登录失效并自动检测一次
  useEffect(() => {
    if (!INIT_QQ.state?.found) void refreshLogin();
    if (!INIT_NE.state?.found) void refreshNetease();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // 运行中满 30 分钟: 缓存必定失效清除, 显示登录失效并自动重新检测
  useEffect(() => {
    const timer = window.setInterval(() => {
      const q = readCache<LoginState>(CACHE_QQ);
      if (q.expired) {
        setLogin(null);
        setLoginStale(false);
        setLoginExpired(true);
        void refreshLogin();
      }
      const n = readCache<NeLogin>(CACHE_NE);
      if (n.expired) {
        setNe(null);
        setNeStale(false);
        setNeExpired(true);
        void refreshNetease();
      }
    }, 15000);
    return () => window.clearInterval(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);


  const anyReady = !!login?.found || !!ne?.found;
  const busy = (loginLoading && !login?.found) || (neLoading && !ne?.found);

  function renderSearchGate() {
    if (busy) {
      return (
        <div className="empty-state">
          <div className="empty-icon">🍊</div>
          <h2>正在读取客户端登录状态</h2>
          <p>扫描 QQ 音乐与网易云音乐进程，通常几秒内完成…</p>
          <Spinner size={30} />
        </div>
      );
    }
    if (!anyReady) {
      return (
        <div className="empty-state">
          <div className="empty-icon">🎧</div>
          <h2>
            {loginExpired || neExpired
              ? "登录态已失效（超过 30 分钟）"
              : "需要至少一个客户端登录"}
          </h2>
          <p>打开对应客户端并登录，然后点下面的按钮检测该客户端</p>
          <div className="gate-actions">
            <button
              className="primary-btn"
              onClick={() => void refreshLogin()}
              disabled={loginLoading}
            >
              {loginLoading ? "检测中…" : "检测 QQ 音乐"}
            </button>
            <button
              className="ghost-btn"
              onClick={() => void refreshNetease()}
              disabled={neLoading}
            >
              {neLoading ? "检测中…" : "检测 网易云音乐"}
            </button>
          </div>
          <p className="gate-hint">本地音乐、我的歌单、设置不需要登录</p>
        </div>
      );
    }
    return (
      <SearchView authst={login?.authst ?? ""} uin={login?.uin ?? ""} ne={ne} />
    );
  }

  function renderMain() {
    switch (view) {
      case "search":
        return renderSearchGate();
      case "recent":
        return <RecentView />;
      case "library":
        return <LibraryView />;
      case "playlist":
        return (
          <PlaylistView
            authst={login?.authst ?? ""}
            uin={login?.uin ?? ""}
            ne={ne}
          />
        );
      case "download":
        return <DownloadView />;
      case "settings":
        return <SettingsView />;
      default:
        return null;
    }
  }

  const neVip = (ne?.vip_type ?? 0) > 0;

  return (
    <div
      className={`app ${bgUrl ? "has-bg" : ""}`}
      style={
        {
          ...(bgUrl
            ? {
                "--bg-image": `url("${bgUrl}")`,
                "--bg-scrim": String(bgScrim),
                "--bg-dim": String(1 - bgDim),
              }
            : {}),
          ...inkVars,
        } as unknown as React.CSSProperties
      }
    >
      <div className="app-body">
        <aside className="sidebar">
          <div className="sidebar-logo">
            <img className="logo-mark" src={logoUrl} alt="柚见音乐" />
            <div className="logo-text">
              <b>柚见音乐</b>
              <span>youjmusic</span>
            </div>
          </div>

          <nav className="sidebar-nav">
            {NAV.map((item) => (
              <button
                key={item.key}
                className={`nav-item ${view === item.key ? "active" : ""}`}
                onClick={() => go(item.key)}
              >
                <span className="nav-icon">{item.icon}</span>
                <span>{item.label}</span>
                {item.key === "download" && activeCount > 0 && (
                  <span className="nav-badge">{activeCount}</span>
                )}
              </button>
            ))}
          </nav>

          <button
            className="gh-link"
            onClick={() => void openGithub()}
            title="打开 GitHub 开源主页"
          >
            <svg
              className="gh-icon"
              viewBox="0 0 24 24"
              width="17"
              height="17"
              fill="currentColor"
              aria-hidden="true"
            >
              <path d="M12 .3a12 12 0 0 0-3.8 23.4c.6.1.8-.3.8-.6v-2.1c-3.3.7-4-1.6-4-1.6-.6-1.4-1.4-1.8-1.4-1.8-1.1-.8.1-.8.1-.8 1.2.1 1.9 1.3 1.9 1.3 1.1 1.9 3 1.3 3.7 1 .1-.8.4-1.3.8-1.6-2.7-.3-5.5-1.3-5.5-5.9 0-1.3.5-2.4 1.2-3.2-.1-.3-.5-1.5.1-3.2 0 0 1-.3 3.3 1.2a11.5 11.5 0 0 1 6 0c2.3-1.5 3.3-1.2 3.3-1.2.6 1.7.2 2.9.1 3.2.8.8 1.2 1.9 1.2 3.2 0 4.6-2.8 5.6-5.5 5.9.4.4.8 1.1.8 2.2v3.3c0 .3.2.7.8.6A12 12 0 0 0 12 .3z" />
            </svg>
            <span className="gh-link-text">GitHub 开源主页</span>
            <span className="gh-link-action">跳转 ↗</span>
          </button>

          <button
            className="theme-toggle"
            onClick={() => setThemeOpen(true)}
            title="选择主题"
          >
            <span className={`theme-swatch ${theme}`} />
            <span className="theme-toggle-text">
              {themeName(theme)}主题
            </span>
            <span className="theme-toggle-action">切换</span>
          </button>

          <div className="sidebar-footer">
            <div
              className={`login-card ${
                login?.found ? "ok" : login || loginExpired ? "err" : "idle"
              }`}
              onClick={() => void refreshLogin()}
              title={
                login?.found
                  ? "点击重新检测 QQ 音乐"
                  : loginExpired
                    ? "登录失效（超过 30 分钟），点击重新检测 QQ 音乐"
                    : "点击检测 QQ 音乐"
              }
            >
              <div className="lc-top">
                <span className="status-dot" />
                <span className="lc-title">QQ 音乐</span>
                {loginExpired && !login?.found && (
                  <span className="expired-tag">登录失效</span>
                )}
                {login?.found && loginStale && <span className="cache-tag">缓存</span>}
                {login?.found && login.vip && <span className="vip-tag">VIP</span>}
                <span className={`lc-act ${loginLoading ? "busy" : ""}`}>
                  {loginLoading ? "检测中" : login?.found ? "重检" : "检测"}
                </span>
              </div>
              <div className="lc-sub" title={loginError}>
                {login?.found
                  ? `uin: ${login.uin}`
                  : loginLoading
                    ? loginExpired
                      ? "登录失效，正在自动检测…"
                      : "正在扫描进程内存…"
                    : loginError ||
                      (loginExpired
                        ? "登录失效，点击卡片重新检测"
                        : "未检测，点击卡片检测")}
              </div>
            </div>

            <div
              className={`login-card ${
                ne?.found ? "ok" : ne || neExpired ? "err" : "idle"
              }`}
              onClick={() => void refreshNetease()}
              title={
                ne?.found
                  ? "点击重新检测网易云音乐"
                  : neExpired
                    ? "登录失效（超过 30 分钟），点击重新检测网易云音乐"
                    : "点击检测网易云音乐"
              }
            >
              <div className="lc-top">
                <span className="status-dot" />
                <span className="lc-title">网易云音乐</span>
                {neExpired && !ne?.found && (
                  <span className="expired-tag">登录失效</span>
                )}
                {ne?.found && neStale && <span className="cache-tag">缓存</span>}
                {ne?.found && neVip && <span className="vip-tag">VIP</span>}
                <span className={`lc-act ${neLoading ? "busy" : ""}`}>
                  {neLoading ? "检测中" : ne?.found ? "重检" : "检测"}
                </span>
              </div>
              <div className="lc-sub" title={ne?.message}>
                {ne?.found
                  ? ne.nickname
                  : neLoading
                    ? neExpired
                      ? "登录失效，正在自动检测…"
                      : "正在扫描进程内存…"
                    : ne?.message ||
                      (neExpired
                        ? "登录失效，点击卡片重新检测"
                        : "未检测，点击卡片检测")}
              </div>
            </div>
          </div>

        </aside>

        <main className="main">
          <div className="main-scroll">{renderMain()}</div>
        </main>
      </div>

      <PlayerBar />
      <PlayerView />
      <ThemePicker open={themeOpen} onClose={() => setThemeOpen(false)} />
      <ToastHost />
    </div>
  );
}

/** 全局操作反馈: 下一首播放 / 切换模式 / 清空列表 等 */
function ToastHost() {
  const p = usePlayer();
  if (!p.notice) return null;
  return (
    <div
      className="app-toast"
      style={{ color: "#f8f5ff", WebkitTextFillColor: "#f8f5ff" }}
      onClick={p.clearNotice}
      title="点击关闭"
    >
      <span className="app-toast-dot" />
      {p.notice}
    </div>
  );
}

export default function App() {
  return (
    <ThemeProvider>
      <SettingsProvider>
        <TaskProvider>
          <PlayerProvider>
            <SearchProvider>
              <Shell />
            </SearchProvider>
          </PlayerProvider>
        </TaskProvider>
      </SettingsProvider>
    </ThemeProvider>
  );
}
