// 通用 UI 组件: 加载圈 / 弹层 / 封面图
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { convertFileSrc } from "@tauri-apps/api/core";

/** 把底层异常转成可读文案 */
export function friendlyError(e: unknown): string {
  const s = String(e);
  if (s.includes("invoke") || s.includes("__TAURI")) {
    return "桌面程序未连接：浏览器预览模式下部分功能不可用，请在 柚见音乐（youjmusic）里操作";
  }
  if (s.includes("os error 3") || s.includes("系统找不到指定的路径")) {
    return "目录不存在，请到「设置」里重新选择下载目录";
  }
  if (s.includes("os error 5") || s.includes("拒绝访问")) {
    return "没有写入权限，请换一个下载目录";
  }
  return s;
}

/** 旋转加载圈: size 像素, label 可选文案 */
export function Spinner({ size = 18, label }: { size?: number; label?: string }) {
  return (
    <span className="spinner-wrap">
      <span
        className="spinner"
        style={{ width: size, height: size, borderWidth: Math.max(2, size / 8) }}
      />
      {label && <span className="spinner-label">{label}</span>}
    </span>
  );
}

/** 居中大号加载态, 用于整块区域 */
export function LoadingBlock({ text = "加载中…" }: { text?: string }) {
  return (
    <div className="loading-block">
      <Spinner size={34} />
      <div className="loading-text">{text}</div>
    </div>
  );
}

/** 通用弹层 */
export function Modal({
  open,
  title,
  onClose,
  children,
  footer,
  width = 420,
}: {
  open: boolean;
  title: string;
  onClose: () => void;
  children: React.ReactNode;
  footer?: React.ReactNode;
  width?: number;
}) {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;
  // 用 portal 挂到 body: 否则弹窗会被 .main-scroll 的 overflow / backdrop-filter
  // 裁剪或变成局部层叠上下文 (表现为点按钮不出现, 切换页面才冒出来)
  return createPortal(
    <div className="modal-mask" onMouseDown={onClose}>
      <div
        className="modal-card"
        style={{ width }}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="modal-head">
          <h3>{title}</h3>
          <button className="icon-btn" onClick={onClose} title="关闭">
            ✕
          </button>
        </div>
        <div className="modal-body">{children}</div>
        {footer && <div className="modal-foot">{footer}</div>}
      </div>
    </div>,
    document.body,
  );
}

/**
 * 封面: 支持 http URL 与本地绝对路径 (自动转 asset 协议)
 * 加载失败时显示占位音符
 */
export function Cover({
  src,
  alt = "",
  className = "",
  rounded = 12,
}: {
  src?: string | null;
  alt?: string;
  className?: string;
  rounded?: number;
}) {
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [src]);

  const resolved = (() => {
    if (!src) return "";
    if (/^https?:\/\//i.test(src) || src.startsWith("asset:") || src.startsWith("data:")) {
      return src;
    }
    try {
      return convertFileSrc(src);
    } catch {
      return "";
    }
  })();

  if (!resolved || failed) {
    return (
      <div
        className={`cover-fallback ${className}`}
        style={{ borderRadius: rounded }}
      >
        ♪
      </div>
    );
  }

  return (
    <img
      className={`cover-img ${className}`}
      style={{ borderRadius: rounded }}
      src={resolved}
      alt={alt}
      loading="lazy"
      referrerPolicy="no-referrer"
      onError={() => setFailed(true)}
    />
  );
}


/** 来源标签: qq / netease / mixed */
export function SrcTag({ source }: { source?: string | null }) {
  const s = source === "netease" ? "ne" : source === "mixed" ? "mix" : "qq";
  const label =
    source === "netease" ? "网易" : source === "mixed" ? "混合" : "QQ";
  return <span className={`src-tag ${s}`}>{label}</span>;
}
