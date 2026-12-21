//! 应用设置持久化 (JSON 存到 app config 目录)
//!
//! 目前只有两项: 下载输出目录、是否同时保存封面

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::Manager;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// 下载/本地音乐统一目录
    #[serde(default = "default_output_dir")]
    pub output_dir: String,
    /// 下载时是否保存封面 jpg
    #[serde(default = "default_true")]
    pub save_cover: bool,
    /// 默认下载音质: 0=SQ无损 1=HQ高品质320k 2=标准192k (默认 1)
    #[serde(default)]
    pub quality: i32,
    /// 网易云默认音质: 0=标准 1=极高 2=无损 3=高解析度无损 4=高清臻音
    #[serde(default = "default_ne_quality")]
    pub netease_quality: i32,
    /// 界面背景图片路径 (空 = 不用)
    #[serde(default)]
    pub background_image: String,
    /// 背景图遮罩浓度 0-100 (越大文字越清晰)
    #[serde(default = "default_bg_fade")]
    pub background_fade: i32,
    /// 背景图额外压暗 0-85 (亮背景图看不清文字时调高)
    #[serde(default)]
    pub background_dim: i32,
    /// 背景图上的文字明暗 0-100 (100=白字, 0=深色字), 背景亮度不受影响
    #[serde(default = "default_bg_ink")]
    pub background_ink: i32,
    /// 同时下载任务数上限 1-10 (默认 5, 太高易被音源风控)
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: i32,
}

fn default_max_concurrent() -> i32 {
    5
}

fn default_bg_fade() -> i32 {
    0
}

fn default_bg_ink() -> i32 {
    // -1 = 跟随主题 (浅色主题自动深字, 其余白字)
    -1
}

fn default_ne_quality() -> i32 {
    1
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            output_dir: default_output_dir(),
            save_cover: true,
            // 默认「HQ 高品质 (320k)」
            quality: 1,
            netease_quality: 1,
            background_image: String::new(),
            background_fade: 0,
            background_dim: 0,
            background_ink: -1,
            max_concurrent: 5,
        }
    }
}

/// 默认目录: %USERPROFILE%\Music\QQMusic_Unlocked
/// 旧版默认目录 (启动时自动迁移到新目录)
pub fn legacy_output_dir() -> String {
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| String::from("C:/"));
    std::path::Path::new(&home)
        .join("Music")
        .join("QQMusic_Unlocked")
        .to_string_lossy()
        .to_string()
}

/// 默认下载目录: D:/youzi_music (D 盘不可用时回退旧路径)
pub fn default_output_dir() -> String {
    if std::path::Path::new("D:/").exists() {
        String::from("D:/youzi_music")
    } else {
        legacy_output_dir()
    }
}

/// 递归复制目录里的文件 (保留原文件, 失败只记日志)
fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> (u64, u64) {
    let mut ok = 0u64;
    let mut fail = 0u64;
    let Ok(rd) = std::fs::read_dir(from) else {
        return (0, 0);
    };
    let _ = std::fs::create_dir_all(to);
    for entry in rd.flatten() {
        let src = entry.path();
        if !src.is_file() {
            continue;
        }
        let dst = to.join(entry.file_name());
        if dst.exists() {
            ok += 1;
            continue;
        }
        match std::fs::copy(&src, &dst) {
            Ok(_) => ok += 1,
            Err(_) => fail += 1,
        }
    }
    (ok, fail)
}

/// 把旧目录的 music/covers/lyrics 迁移到新目录并改写数据库中的路径
pub fn migrate_dir(app: &tauri::AppHandle, from: &str, to: &str) {
    if from.trim().is_empty() || to.trim().is_empty() || from == to {
        return;
    }
    let (f, t) = (
        std::path::Path::new(from.trim()),
        std::path::Path::new(to.trim()),
    );
    if !f.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(t);
    let mut moved = 0u64;
    for sub in ["music", "covers", "lyrics"] {
        let (ok, fail) = copy_tree(&f.join(sub), &t.join(sub));
        moved += ok;
        if fail > 0 {
            eprintln!("[migrate] {}/{}: {} 个文件复制失败", from, sub, fail);
        }
    }
    if let Err(e) = crate::playlist::migrate_paths(app, from.trim(), to.trim()) {
        eprintln!("[migrate] 歌单路径改写失败: {}", e);
    }
    crate::library::migrate_local_paths(app, from.trim(), to.trim());
    eprintln!("[migrate] {} -> {}: 复制 {} 个文件 (原文件保留)", from, to, moved);
}

fn settings_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("取配置目录失败: {}", e))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建配置目录失败: {}", e))?;
    Ok(dir.join("settings.json"))
}

/// 读取设置, 文件不存在或损坏时返回默认值
pub fn load(app: &tauri::AppHandle) -> Settings {
    let p = match settings_path(app) {
        Ok(p) => p,
        Err(_) => return Settings::default(),
    };
    let mut s: Settings = match std::fs::read_to_string(&p) {
        Ok(t) => serde_json::from_str(&t).unwrap_or_default(),
        Err(_) => Settings::default(),
    };

    // 版本迁移: 旧的「用户目录\Music\QQMusic_Unlocked」-> D://youzi_music
    let legacy = legacy_output_dir();
    let target = default_output_dir();
    let using_legacy = s.output_dir.trim().is_empty() || s.output_dir.trim() == legacy;
    if using_legacy && target != legacy {
        migrate_dir(app, &legacy, &target);
        s.output_dir = target;
        let _ = save(app, &s);
        eprintln!("[migrate] 默认下载目录已切换为 {}", s.output_dir);
    }
    s
}

/// 把当前下载目录整体迁移到目标目录, 并把设置切过去
#[tauri::command(rename = "migrate_output_dir")]
pub fn migrate_output_dir_cmd(
    app: tauri::AppHandle,
    from: String,
    to: String,
) -> Result<String, String> {
    let f = from.trim().to_string();
    let t = to.trim().to_string();
    if f.is_empty() || t.is_empty() {
        return Err("源目录或目标目录为空".to_string());
    }
    if f == t {
        return Ok("已经是目标目录, 无需迁移".to_string());
    }
    if !std::path::Path::new(&f).exists() {
        // 源目录不存在: 只切设置
        let mut s = load(&app);
        s.output_dir = t.clone();
        save(&app, &s)?;
        return Ok(format!("源目录不存在, 已直接切换为 {}", t));
    }
    migrate_dir(&app, &f, &t);
    let mut s = load(&app);
    s.output_dir = t.clone();
    save(&app, &s)?;
    Ok(format!("已迁移到 {}（原文件保留，可手动删除）", t))
}

pub fn save(app: &tauri::AppHandle, s: &Settings) -> Result<(), String> {
    let p = settings_path(app)?;
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(&p, text).map_err(|e| format!("写入设置失败: {}", e))
}

#[tauri::command(rename = "get_settings")]
pub fn get_settings_cmd(app: tauri::AppHandle) -> Settings {
    load(&app)
}

#[tauri::command(rename = "save_settings")]
pub fn save_settings_cmd(app: tauri::AppHandle, settings: Settings) -> Result<Settings, String> {
    save(&app, &settings)?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_output_dir_not_empty() {
        let d = default_output_dir();
        assert!(!d.is_empty());
        // 新默认是 D:/youzi_music; D 盘不可用时回退到旧路径
        assert!(
            d.contains("youzi_music") || d.contains("QQMusic_Unlocked"),
            "unexpected dir: {}",
            d
        );
        // 旧路径工具仍在 (迁移用)
        assert!(legacy_output_dir().contains("QQMusic_Unlocked"));
    }

    #[test]
    fn test_settings_roundtrip() {
        let s = Settings {
            output_dir: r"D:\Music\test".to_string(),
            save_cover: false,
            quality: 2,
            netease_quality: 3,
            background_image: r"D://bg.jpg".to_string(),
            background_fade: 60,
            background_dim: 30,
            background_ink: 20,
            max_concurrent: 3,
        };
        let j = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&j).unwrap();
        assert_eq!(back.output_dir, s.output_dir);
        assert!(!back.save_cover);
        assert_eq!(back.quality, 2);
        assert_eq!(back.netease_quality, 3);
        assert_eq!(back.background_fade, 60);
        assert_eq!(back.background_dim, 30);
        assert_eq!(back.background_ink, 20);
        assert!(back.background_image.ends_with("bg.jpg"));
        assert_eq!(back.max_concurrent, 3);
    }
}
