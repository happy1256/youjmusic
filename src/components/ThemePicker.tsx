// 主题选择弹窗: 每张卡片用对应主题自己的配色渲染预览
import { THEMES, useTheme } from "../lib/theme";
import { Modal } from "../lib/ui";

export function ThemePicker({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const { theme, setTheme } = useTheme();

  return (
    <Modal open={open} title="选择主题" onClose={onClose} width={600}>
      <div className="theme-grid">
        {THEMES.map((t) => (
          <button
            key={t.key}
            className={`theme-card ${theme === t.key ? "active" : ""}`}
            data-theme={t.key}
            onClick={() => {
              setTheme(t.key);
              onClose();
            }}
            title={t.desc}
          >
            {/* 用该主题变量渲染的迷你界面 */}
            <div className="tc-preview">
              <div className="tc-side">
                <span className="tc-dot" />
                <span className="tc-line" />
                <span className="tc-line short" />
              </div>
              <div className="tc-main">
                <span className="tc-title">柚见音乐</span>
                <span className="tc-pill">本地音乐</span>
                <span className="tc-bar">
                  <i />
                </span>
                <span className="tc-play">▶</span>
              </div>
            </div>
            <div className="tc-foot">
              <span className="tc-name">{t.name}</span>
              <span className="tc-kind">{t.dark ? "暗色" : "亮色"}</span>
              <span className="tc-check">{theme === t.key ? "✓" : ""}</span>
            </div>
          </button>
        ))}
      </div>
      <div className="theme-tip">
        每张卡片就是该主题实际配色（底色 / 品牌色 / 播放条）。选中后立即生效并记住。
      </div>
    </Modal>
  );
}
