import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  cleanupDuplicateTracks,
  findDuplicateTracks,
} from "../lib/api";
import { convertFileSrc } from "@tauri-apps/api/core";
import { BUILD_TAG } from "../lib/version";
import { useSettings } from "../lib/settings";
import { QUALITY_OPTIONS } from "../lib/quality";
import "../styles/settings.css";
import logoUrl from "../assets/logo.png";

export function SettingsView() {
  const { settings, update, ready } = useSettings();

  /** 本地图片路径 -> asset 协议 (预览用) */
  function assetUrl(p: string): string {
    try {
      return convertFileSrc(p);
    } catch {
      return "";
    }
  }

  /** 检测重复歌曲 */
  async function checkDup() {
    setMsg("正在检测重复歌曲…");
    try {
      const groups = await findDuplicateTracks();
      if (groups.length === 0) {
        setMsg("没有发现重复歌曲（同一首歌不同音质也算重复）");
        return;
      }
      const total = groups.reduce((n, g) => n + g.files.length, 0);
      const preview = groups
        .slice(0, 3)
        .map((g) => `「${g.title}」×${g.files.length}`)
        .join("、");
      setMsg(`发现 ${groups.length} 组重复（共 ${total} 个文件）：${preview}${groups.length > 3 ? " …" : ""}`);
    } catch (e) {
      setMsg(String(e));
    }
  }

  async function cleanDup() {
    try {
      const r = await cleanupDuplicateTracks();
      setMsg(r);
    } catch (e) {
      setMsg(String(e));
    }
  }

  async function pickBg() {
    const picked = await open({
      multiple: false,
      title: "选择背景图片",
      filters: [{ name: "图片", extensions: ["jpg", "jpeg", "png", "webp"] }],
    });
    if (typeof picked === "string" && picked) {
      await update({ background_image: picked });
      setMsg("已设置背景图片");
    }
  }
  const [dir, setDir] = useState(settings.output_dir);
  const [msg, setMsg] = useState("");

  // 设置从后端加载完成后同步到输入框
  useEffect(() => {
    setDir(settings.output_dir);
  }, [settings.output_dir]);

  async function chooseDir() {
    try {
      const picked = await open({
        directory: true,
        multiple: false,
        title: "选择下载目录",
        defaultPath: settings.output_dir || undefined,
      });
      if (typeof picked === "string" && picked) {
        setDir(picked);
        await update({ output_dir: picked });
        setMsg("已保存下载目录");
        setTimeout(() => setMsg(""), 1800);
      }
    } catch (e) {
      setMsg(String(e));
    }
  }

  async function applyManual() {
    if (!dir.trim()) return;
    await update({ output_dir: dir.trim() });
    setMsg("已保存下载目录");
    setTimeout(() => setMsg(""), 1800);
  }

  return (
    <div className="settings-view">
      <div className="page-head">
        <div>
          <div className="page-title">设置</div>
          <div className="page-sub">下载与本地音乐共用同一个目录</div>
        </div>
      </div>

      <div className="st-card">
        <div className="st-card-head">
          <span className="st-card-icon">📁</span>
          <div>
            <div className="st-card-title">下载目录</div>
            <div className="st-card-sub">
              会自动在该目录下建立 music / covers / lyrics 三个子目录，
              分别存放歌曲、封面、歌词；删除歌曲时三者一并删除
            </div>
          </div>
        </div>

        <div className="st-row">
          <input
            className="text-input st-dir"
            value={dir}
            placeholder="例如 D:\Music\QQMusic_Unlocked"
            onChange={(e) => setDir(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void applyManual();
            }}
          />
          <button className="ghost-btn" onClick={chooseDir}>
            浏览…
          </button>
          <button
            className="primary-btn"
            onClick={applyManual}
            disabled={!ready || !dir.trim() || dir.trim() === settings.output_dir}
          >
            保存
          </button>
        </div>

        <div className="st-hint">
          当前生效：<code>{settings.output_dir || "未设置"}</code>
        </div>
      </div>

      <div className="st-card">
        <div className="st-card-head">
          <span className="st-card-icon">⚡</span>
          <div>
            <div className="st-card-title">同时下载数</div>
            <div className="st-card-sub">
              下载队列一次同时跑几个任务（默认 5）。调高更快但更容易被音源风控
            </div>
          </div>
        </div>
        <div className="st-fade">
          <span>并行任务</span>
          <input
            className="slider"
            type="range"
            min={1}
            max={10}
            step={1}
            value={settings.max_concurrent}
            onChange={(e) =>
              void update({ max_concurrent: Number(e.target.value) })
            }
          />
          <span className="st-fade-val">{settings.max_concurrent} 个</span>
        </div>
        <div className="st-card-sub" style={{ marginTop: 8 }}>
          其余任务自动排队，进度在「下载队列」里查看
        </div>
      </div>

      <div className="st-card">
        <div className="st-card-head">
          <span className="st-card-icon">🗂</span>
          <div>
            <div className="st-card-title">重复歌曲检测</div>
            <div className="st-card-sub">
              同一首歌即使音质/格式/文件名不同也识别为重复（按 歌手+歌名 的
              SHA256 判断）；下载更高音质时会自动清理低音质旧文件
            </div>
          </div>
        </div>
        <div className="st-bg-actions">
          <button className="ghost-btn" onClick={() => void checkDup()}>
            🔍 检测重复
          </button>
          <button className="ghost-btn" onClick={() => void cleanDup()}>
            🧹 一键清理（保留最高音质）
          </button>
        </div>
      </div>

      <div className="st-card">
        <div className="st-card-head">
          <span className="st-card-icon">🖼</span>
          <div>
            <div className="st-card-title">界面背景图片</div>
            <div className="st-card-sub">
              图片与当前主题叠加：主题底色做半透明遮罩，文字始终清晰
            </div>
          </div>
        </div>
        <div
          className={`st-bg-preview ${settings.background_image ? "has" : ""}`}
          style={
            settings.background_image
              ? { backgroundImage: `url("${assetUrl(settings.background_image)}")` }
              : undefined
          }
        >
          {!settings.background_image && "还没有设置背景图片"}
        </div>
        <div className="st-bg-actions">
          <button className="primary-btn" onClick={() => void pickBg()}>
            {settings.background_image ? "更换图片" : "选择图片"}
          </button>
          {settings.background_image && (
            <button
              className="ghost-btn"
              onClick={() => {
                void update({ background_image: "" });
                setMsg("已清除背景图片");
              }}
            >
              清除
            </button>
          )}
          <span className="st-path ellipsis" title={settings.background_image}>
            {settings.background_image || "支持 jpg / png / webp"}
          </span>
        </div>
        <div className="st-fade">
          <span>遮罩浓度</span>
          <input
            className="slider"
            type="range"
            min={0}
            max={95}
            step={1}
            value={settings.background_fade}
            onChange={(e) =>
              void update({ background_fade: Number(e.target.value) })
            }
          />
          <span className="st-fade-val">{settings.background_fade}%</span>
        </div>
        <div className="st-fade">
          <span>背景压暗</span>
          <input
            className="slider"
            type="range"
            min={0}
            max={85}
            step={1}
            value={settings.background_dim}
            onChange={(e) =>
              void update({ background_dim: Number(e.target.value) })
            }
          />
          <span className="st-fade-val">{settings.background_dim}%</span>
        </div>
        <div className="st-card-sub" style={{ marginTop: 6 }}>
          背景图太亮、文字看不清时把「背景压暗」调高；文字会自动加阴影提升可读性
        </div>
      </div>

      <div className="st-card">
        <div className="st-card-head">
          <span className="st-card-icon">🔤</span>
          <div>
            <div className="st-card-title">文字明暗</div>
            <div className="st-card-sub">
              0 = 深色字（适合亮背景/浅色主题），100 = 白字（适合暗背景/暗色主题）
            </div>
          </div>
        </div>
        <div className="st-fade">
          <span>文字颜色</span>
          <input
            className="slider"
            type="range"
            min={0}
            max={100}
            step={1}
            value={Math.max(0, settings.background_ink)}
            onChange={(e) =>
              void update({ background_ink: Number(e.target.value) })
            }
          />
          <span className="st-fade-val">
            {settings.background_ink}
          </span>
        </div>
        <div className="st-card-sub" style={{ marginTop: 6 }}>
          切换主题时会自动重置为该主题推荐值（晨光/奶油 0，其余 100），之后可手动微调。
          与是否有背景图无关
        </div>
      </div>

      <div className="st-card">
        <div className="st-card-head">
          <span className="st-card-icon">🎚</span>
          <div>
            <div className="st-card-title">默认下载音质</div>
            <div className="st-card-sub">
              搜索页与歌单批量下载都用这一档；批量下载前还可以临时换
            </div>
          </div>
        </div>
        <div className="st-quality">
          {QUALITY_OPTIONS.map((q) => (
            <button
              key={q.value}
              className={`st-q-item ${settings.quality === q.value ? "active" : ""}`}
              onClick={() => void update({ quality: q.value })}
            >
              <span className="st-q-badge">{q.badge}</span>
              <span className="st-q-text">
                <span className="st-q-label">{q.label}</span>
                <span className="st-q-hint">{q.hint}</span>
              </span>
              <span className="st-q-check">
                {settings.quality === q.value ? "✓" : ""}
              </span>
            </button>
          ))}
        </div>
      </div>

      <div className="st-card">
        <div className="st-card-head">
          <span className="st-card-icon">🖼</span>
          <div>
            <div className="st-card-title">保存封面</div>
            <div className="st-card-sub">
              下载歌曲时同时保存专辑封面（{`{歌名}.jpg`}），播放页与本地音乐都会用它
            </div>
          </div>
        </div>
        <label className="st-switch-row">
          <span>下载时保存封面</span>
          <span
            className={`st-switch ${settings.save_cover ? "on" : ""}`}
            onClick={() => void update({ save_cover: !settings.save_cover })}
            role="switch"
            aria-checked={settings.save_cover}
          >
            <span className="st-switch-dot" />
          </span>
        </label>
      </div>

      <div className="st-card st-about">
        <div className="st-card-head">
          <span className="st-card-icon">
            <img className="st-about-logo" src={logoUrl} alt="" />
          </span>
          <div>
            <div className="st-card-title">关于</div>
            <div className="st-card-sub">
              柚见音乐（youjmusic）· 开源免费的本地音乐下载与播放器。
              下载的音质取决于账号权限，无损 FLAC 需要 QQ 音乐会员。
            </div>
          </div>
        </div>
      </div>

      {msg && (
        <div
          className="st-toast"
          style={{ color: "#f8f5ff", WebkitTextFillColor: "#f8f5ff" }}
        >
          {msg}
        </div>
      )}
    
      <div className="st-build-tag">界面版本：{BUILD_TAG}</div>
    </div>
  );
}
