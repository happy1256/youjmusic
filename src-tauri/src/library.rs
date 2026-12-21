//! 本地音乐库扫描

use rusqlite::{params, Connection};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::Manager;

#[derive(Debug, Clone, Serialize)]
pub struct LocalTrack {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub ext: String,
    /// 同名封面图路径 (a.flac -> a.jpg), 没有则 None
    pub cover: Option<String>,
    /// 同名歌词路径 (a.flac -> a.lrc), 没有则 None
    pub lyric: Option<String>,
    /// 来源: qq | netease (下载时记录, 未知为 qq)
    pub source: String,
    /// 文件修改时间 (ms)
    pub mtime: i64,
    /// 首次加入本地库的时间 (ms) —— 默认排序用, 最新的排最上面
    pub added_at: i64,
    /// 歌曲身份键: sha256(归一化 歌手-歌名), 与音质/格式无关
    pub song_key: String,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 找同名附属文件: 先找同目录 (旧结构), 再找上两级目录下的分类子目录
/// 例如 `.../QQMusic_Unlocked/music/a.flac` -> `.../QQMusic_Unlocked/covers/a.jpg`
fn find_asset(audio: &std::path::Path, sub: &str, exts: &[&str]) -> Option<String> {
    let stem = audio.file_stem()?.to_string_lossy().to_string();

    // 1) 同目录
    for e in exts {
        let c = audio.with_extension(e);
        if c.exists() {
            return Some(c.to_string_lossy().to_string());
        }
    }

    // 2) 上两级/covers|lyrics/xxx.ext
    if let Some(parent) = audio.parent() {
        if let Some(gp) = parent.parent() {
            for e in exts {
                let c = gp.join(sub).join(format!("{}.{}", stem, e));
                if c.exists() {
                    return Some(c.to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

/// 找与音频同名的封面图
fn find_cover(audio: &std::path::Path) -> Option<String> {
    find_asset(audio, "covers", &["jpg", "jpeg", "png", "webp"])
}

/// 找与音频同名的歌词文件
fn find_lyric(audio: &std::path::Path) -> Option<String> {
    find_asset(audio, "lyrics", &["lrc"])
}

/// 按音频绝对路径找同名歌词 (供歌单列表补齐旧数据)
pub(crate) fn find_lyric_of(path: &str) -> Option<String> {
    find_lyric(std::path::Path::new(path))
}

/// 删除一首本地歌曲 (音频 + 封面 + 歌词一起删), 返回被删除的文件路径
#[tauri::command(rename = "delete_local_track")]
pub fn delete_local_track_cmd(
    app: tauri::AppHandle,
    path: String,
) -> Result<Vec<String>, String> {
    let p = std::path::Path::new(&path);
    if !p.exists() {
        return Err(format!("文件不存在: {}", path));
    }

    let mut removed: Vec<String> = Vec::new();

    // 先收集附属文件路径 (必须在删音频前算, 否则 find_asset 找不到同名)
    let mut extras: Vec<String> = Vec::new();
    if let Some(c) = find_cover(p) {
        extras.push(c);
    }
    if let Some(l) = find_lyric(p) {
        extras.push(l);
    }

    std::fs::remove_file(p).map_err(|e| format!("删除音频失败 [{}]: {}", path, e))?;
    removed.push(path.clone());

    for f in extras {
        if std::fs::remove_file(&f).is_ok() {
            removed.push(f);
        }
    }

    // 同步清理所有歌单里指向该文件的记录
    let _ = crate::playlist::delete_tracks_by_path(&app, &path);
    // 清掉本地列表排序残留
    if let Ok(conn) = db_conn(&app) {
        let _ = conn.execute("DELETE FROM local_order WHERE path = ?1", params![path]);
        let _ = conn.execute("DELETE FROM local_added WHERE path = ?1", params![path]);
    }

    Ok(removed)
}

/// 读取歌词文本 (自动去掉 BOM, 非法 UTF-8 用替换字符兜底)
#[tauri::command(rename = "read_lyric")]
pub fn read_lyric_cmd(path: String) -> Result<String, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("读取歌词失败: {}", e))?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.trim_start_matches('\u{feff}').to_string())
}

// ---------------- 本地列表排序持久化 ----------------

/// 与 playlist 共用同一个 sqlite 文件
fn db_conn(app: &tauri::AppHandle) -> Result<Connection, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("取数据目录失败: {}", e))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建数据目录失败: {}", e))?;
    let p: PathBuf = dir.join("library.db");
    let conn = Connection::open(&p).map_err(|e| format!("打开数据库失败: {}", e))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS local_order (
             path       TEXT    PRIMARY KEY,
             sort_order INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS local_source (
             path   TEXT PRIMARY KEY,
             source TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS local_added (
             path     TEXT    PRIMARY KEY,
             added_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS local_song (
             key  TEXT NOT NULL,
             path TEXT NOT NULL,
             size INTEGER NOT NULL,
             fmt  TEXT NOT NULL,
             PRIMARY KEY (key, path)
         );",
    )
    .map_err(|e| format!("建本地排序表失败: {}", e))?;
    Ok(conn)
}

fn load_order(app: &tauri::AppHandle) -> HashMap<String, i64> {
    let mut map = HashMap::new();
    let Ok(conn) = db_conn(app) else { return map };
    let Ok(mut stmt) = conn.prepare("SELECT path, sort_order FROM local_order") else {
        return map;
    };
    if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
        for row in rows.flatten() {
            map.insert(row.0, row.1);
        }
    }
    map
}

/// 首次加入时间 (ms), 没有记录返回 None
fn load_added(app: &tauri::AppHandle) -> HashMap<String, i64> {
    let mut map = HashMap::new();
    let Ok(conn) = db_conn(app) else { return map };
    let Ok(mut stmt) = conn.prepare("SELECT path, added_at FROM local_added") else {
        return map;
    };
    if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
        for row in rows.flatten() {
            map.insert(row.0, row.1);
        }
    }
    map
}

/// 归一化: 只保留字母数字与中日韩字符, 小写
fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || (*c as u32) > 0x2E80)
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// 歌曲身份键: sha256("歌手-歌名" 归一化) —— 与音质/格式/文件大小无关
pub fn song_key(singer: &str, title: &str) -> String {
    let mut h = Sha256::new();
    h.update(format!("{}-{}", norm(singer), norm(title)).as_bytes());
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

/// 从文件名 (歌手 - 歌名) 算键; 无分隔符则整名当歌名
fn key_of_stem(stem: &str) -> String {
    match stem.split_once(" - ") {
        Some((a, b)) => song_key(a.trim(), b.trim()),
        None => song_key("", stem.trim()),
    }
}

/// 音质等级: 格式优先, 同格式比大小
pub fn quality_rank(fmt: &str, size: i64) -> (i32, i64) {
    let f = match fmt.to_lowercase().as_str() {
        "wav" => 5,
        "flac" => 4,
        "m4a" => 3,
        "ogg" => 2,
        "mp3" => 1,
        _ => 0,
    };
    (f, size)
}

/// 下载目录扫描后重建本地歌曲索引
pub fn rebuild_index(app: &tauri::AppHandle, tracks: &[LocalTrack]) {
    let Ok(conn) = db_conn(app) else { return };
    let _ = conn.execute("DELETE FROM local_song", []);
    let Ok(mut stmt) =
        conn.prepare("INSERT OR REPLACE INTO local_song (key, path, size, fmt) VALUES (?1, ?2, ?3, ?4)")
    else {
        return;
    };
    for t in tracks {
        let _ = stmt.execute(params![t.song_key, t.path, t.size as i64, t.ext]);
    }
}

/// 已下载的同曲命中 (音质最高的那条)
pub fn find_by_key(app: &tauri::AppHandle, key: &str) -> Option<(String, i64, String)> {
    let conn = db_conn(app).ok()?;
    conn.query_row(
        "SELECT path, size, fmt FROM local_song WHERE key = ?1 ORDER BY size DESC LIMIT 1",
        params![key],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)),
    )
    .ok()
}

/// 保留 keep_path 这条, 删除同曲其它文件 (下载到更高音质后清理低音质)
pub fn dedupe_keep(app: &tauri::AppHandle, key: &str, keep_path: &str) -> Vec<String> {
    let Ok(conn) = db_conn(app) else { return vec![] };
    let Ok(mut stmt) = conn.prepare(
        "SELECT path FROM local_song WHERE key = ?1 AND path <> ?2",
    ) else {
        return vec![];
    };
    let others: Vec<String> = stmt
        .query_map(params![key, keep_path], |r| r.get::<_, String>(0))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    drop(stmt);
    let mut removed = Vec::new();
    for p in others {
        let _ = std::fs::remove_file(&p);
        let _ = conn.execute(
            "DELETE FROM local_song WHERE key = ?1 AND path = ?2",
            params![key, p],
        );
        removed.push(p);
    }
    removed
}

#[derive(Serialize)]
pub struct DupFile {
    pub path: String,
    pub size: i64,
    pub fmt: String,
}

#[derive(Serialize)]
pub struct DupGroup {
    pub title: String,
    pub files: Vec<DupFile>,
}

fn dup_groups(app: &tauri::AppHandle) -> Vec<DupGroup> {
    let Ok(conn) = db_conn(app) else { return vec![] };
    let Ok(mut stmt) = conn.prepare("SELECT key FROM local_song GROUP BY key HAVING COUNT(*) > 1")
    else {
        return vec![];
    };
    let keys: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    drop(stmt);

    let mut out = Vec::new();
    for k in keys {
        let mut files = Vec::new();
        if let Ok(mut s2) = conn.prepare(
            "SELECT path, size, fmt FROM local_song WHERE key = ?1 ORDER BY size DESC",
        ) {
            if let Ok(rows) = s2.query_map(params![k], |r| {
                Ok(DupFile {
                    path: r.get(0)?,
                    size: r.get(1)?,
                    fmt: r.get(2)?,
                })
            }) {
                files = rows.flatten().collect();
            }
        }
        if files.len() > 1 {
            let title = std::path::Path::new(&files[0].path)
                .file_stem()
                .and_then(|x| x.to_str())
                .unwrap_or("未知")
                .to_string();
            out.push(DupGroup { title, files });
        }
    }
    out
}

/// 扫描本地库里的重复歌曲 (同一首歌不同音质/格式/文件名)
#[tauri::command(rename = "find_duplicate_tracks")]
pub fn find_duplicate_tracks_cmd(app: tauri::AppHandle) -> Vec<DupGroup> {
    dup_groups(&app)
}

/// 一键清理: 每组保留文件最大的 (通常音质最高), 其余删除
#[tauri::command(rename = "cleanup_duplicate_tracks")]
pub fn cleanup_duplicate_tracks_cmd(app: tauri::AppHandle) -> Result<String, String> {
    let groups = dup_groups(&app);
    let mut removed = 0usize;
    for g in &groups {
        for f in g.files.iter().skip(1) {
            let _ = std::fs::remove_file(&f.path);
            if let Ok(conn) = db_conn(&app) {
                let _ = conn.execute(
                    "DELETE FROM local_song WHERE path = ?1",
                    params![f.path],
                );
            }
            removed += 1;
        }
    }
    Ok(if removed == 0 {
        "没有需要清理的重复文件".to_string()
    } else {
        format!(
            "清理了 {} 个重复文件（共 {} 组，每组保留音质最高的那份）",
            removed,
            groups.len()
        )
    })
}

/// 记录文件来源 (qq / netease), 下载成功后调用
pub fn set_local_source(app: &tauri::AppHandle, path: &str, source: &str) {
    // 顺手把这条写进本地歌曲索引 (无需等下次扫描)
    if let Some(stem) = std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
    {
        let size = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
        let fmt = std::path::Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if let Ok(conn) = db_conn(app) {
            let _ = conn.execute(
                "INSERT OR REPLACE INTO local_song (key, path, size, fmt) VALUES (?1, ?2, ?3, ?4)",
                params![key_of_stem(stem), path, size, fmt],
            );
        }
    }
    if let Ok(conn) = db_conn(app) {
        let _ = conn.execute(
            "INSERT OR IGNORE INTO local_added (path, added_at) VALUES (?1, ?2)",
            params![path, now_ms()],
        );
    }
    if let Ok(conn) = db_conn(app) {
        let _ = conn.execute(
            "INSERT INTO local_source (path, source) VALUES (?1, ?2)
             ON CONFLICT(path) DO UPDATE SET source = excluded.source",
            params![path, source],
        );
    }
}

fn load_sources(app: &tauri::AppHandle) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(conn) = db_conn(app) else { return map };
    let Ok(mut stmt) = conn.prepare("SELECT path, source FROM local_source") else {
        return map;
    };
    if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
        for row in rows.flatten() {
            map.insert(row.0, row.1);
        }
    }
    map
}

/// 下载目录迁移后改写本地表里的绝对路径
pub fn migrate_local_paths(app: &tauri::AppHandle, from: &str, to: &str) {
    let Ok(conn) = db_conn(app) else { return };
    for (table, col) in [
        ("local_order", "path"),
        ("local_source", "path"),
        ("local_added", "path"),
    ] {
        let sql = format!(
            "UPDATE {t} SET {c} = REPLACE({c}, ?1, ?2) WHERE {c} LIKE ?3",
            t = table,
            c = col
        );
        let _ = conn.execute(&sql, params![from, to, format!("%{}%", from)]);
    }
}

/// 在系统文件管理器里打开指定目录 (本地音乐页「打开文件夹」)
#[tauri::command(rename = "open_folder")]
pub fn open_folder_cmd(path: String) -> Result<(), String> {
    let p = std::path::Path::new(&path);
    if !p.is_dir() {
        return Err(format!("目录不存在: {}", path));
    }
    // 下载目录下按类别分了 music / covers / lyrics, 打开时直接进实际存放歌曲的 music
    let music_sub = p.join("music");
    let target = if music_sub.is_dir() {
        music_sub.to_string_lossy().to_string()
    } else {
        path.clone()
    };
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&target)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&target)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&target)
            .spawn()
            .map_err(|e| format!("打开文件夹失败: {}", e))?;
    }
    Ok(())
}

/// 按传入顺序保存本地列表顺序 (拖拽后调用, 永久生效)
#[tauri::command(rename = "reorder_local_tracks")]
pub fn reorder_local_tracks_cmd(
    app: tauri::AppHandle,
    paths: Vec<String>,
) -> Result<(), String> {
    let mut conn = db_conn(&app)?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("开启事务失败: {}", e))?;
    for (i, p) in paths.iter().enumerate() {
        tx.execute(
            "INSERT INTO local_order (path, sort_order) VALUES (?1, ?2)
             ON CONFLICT(path) DO UPDATE SET sort_order = excluded.sort_order",
            params![p, i as i64],
        )
        .map_err(|e| format!("保存排序失败: {}", e))?;
    }
    tx.commit().map_err(|e| format!("提交排序失败: {}", e))?;
    Ok(())
}

/// 扫描目录下的音频文件 (flac/ogg/mp3/wav/m4a)
pub fn scan_dir(dir: &str) -> Result<Vec<LocalTrack>, String> {
    let path = std::path::Path::new(dir);
    if !path.exists() {
        return Err(format!("目录不存在: {}", dir));
    }
    let mut tracks = Vec::new();
    scan_recursive(path, &mut tracks)?;
    // 新下载的排最上面 (无自定义顺序时, 按修改时间倒序)
    tracks.sort_by(|a, b| b.mtime.cmp(&a.mtime));
    Ok(tracks)
}

fn scan_recursive(dir: &std::path::Path, out: &mut Vec<LocalTrack>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let p = entry.path();
        if p.is_dir() {
            scan_recursive(&p, out)?;
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            let ext_l = ext.to_lowercase();
            if matches!(ext_l.as_str(), "flac" | "ogg" | "mp3" | "wav" | "m4a") {
                let name = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("未知")
                    .to_string();
                let meta = p.metadata().ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let mtime = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                let song_key = key_of_stem(&name);
                out.push(LocalTrack {
                    path: p.to_string_lossy().to_string(),
                    name,
                    size,
                    ext: ext_l,
                    cover: find_cover(&p),
                    lyric: find_lyric(&p),
                    source: "qq".to_string(),
                    mtime,
                    added_at: mtime,
                    song_key,
                });
            }
        }
    }
    Ok(())
}

/// 本地列表排序: 未手动拖拽过的在前 (按添加时间倒序, 最新添加最上面),
/// 手动拖拽过的按保存的 sort_order 排
fn sort_local_tracks(list: &mut [LocalTrack], order: &HashMap<String, i64>) {
    list.sort_by(|a, b| {
        match (order.get(&a.path), order.get(&b.path)) {
            (None, None) => b.added_at.cmp(&a.added_at),
            (None, Some(_)) => std::cmp::Ordering::Less,
            (Some(_), None) => std::cmp::Ordering::Greater,
            (Some(x), Some(y)) => x.cmp(y),
        }
    });
}

#[tauri::command(rename = "scan_local_audio")]
pub fn scan_local_audio_cmd(
    app: tauri::AppHandle,
    dir: String,
) -> Result<Vec<LocalTrack>, String> {
    let mut list = scan_dir(&dir)?;
    // 来源标签
    let sources = load_sources(&app);
    for t in list.iter_mut() {
        if let Some(s) = sources.get(&t.path) {
            t.source = s.clone();
        }
    }
    // 重建本地歌曲索引 (sha256 身份键, 供去重/导入识别用)
    rebuild_index(&app, &list);

    // 添加时间: 首次见到时记下 (老文件回填为文件修改时间), 之后不再变化
    let mut added = load_added(&app);
    if let Ok(conn) = db_conn(&app) {
        for t in list.iter_mut() {
            match added.get(&t.path).copied() {
                Some(ts) => t.added_at = ts,
                None => {
                    let ts = if t.mtime > 0 { t.mtime } else { now_ms() };
                    let _ = conn.execute(
                        "INSERT OR IGNORE INTO local_added (path, added_at) VALUES (?1, ?2)",
                        params![t.path, ts],
                    );
                    added.insert(t.path.clone(), ts);
                    t.added_at = ts;
                }
            }
        }
    }

    // 排序: 拖拽过的保持手动顺序; 没拖过的 (含新添加的) 按添加时间倒序, 最新的排最上面
    let order = load_order(&app);
    sort_local_tracks(&mut list, &order);
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 本地列表排序: UPSERT 写入后按 sort_order 读回
    #[test]
    fn test_local_order_upsert() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE local_order (path TEXT PRIMARY KEY, sort_order INTEGER NOT NULL)",
        )
        .unwrap();

        let save = |c: &Connection, paths: &[&str]| {
            for (i, p) in paths.iter().enumerate() {
                c.execute(
                    "INSERT INTO local_order (path, sort_order) VALUES (?1, ?2)
                     ON CONFLICT(path) DO UPDATE SET sort_order = excluded.sort_order",
                    params![p, i as i64],
                )
                .unwrap();
            }
        };
        let read = |c: &Connection| -> Vec<String> {
            let mut st = c
                .prepare("SELECT path FROM local_order ORDER BY sort_order ASC")
                .unwrap();
            st.query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .flatten()
                .collect()
        };

        save(&conn, &["a.flac", "b.flac", "c.flac"]);
        assert_eq!(read(&conn), vec!["a.flac", "b.flac", "c.flac"]);

        // 反序再存一次, 应覆盖而不是重复插入
        save(&conn, &["c.flac", "b.flac", "a.flac"]);
        assert_eq!(read(&conn), vec!["c.flac", "b.flac", "a.flac"]);

        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM local_order", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 3, "UPSERT 不应产生重复行");
    }

    fn mk(path: &str, added_at: i64) -> LocalTrack {
        LocalTrack {
            path: path.to_string(),
            name: path.to_string(),
            size: 0,
            ext: "flac".to_string(),
            cover: None,
            lyric: None,
            source: "qq".to_string(),
            mtime: added_at,
            added_at,
            song_key: String::new(),
        }
    }

    /// 默认排序: 按添加时间倒序 (最新在最上面); 手动拖拽过的保持手动顺序
    #[test]
    fn test_default_sort_by_added_at() {
        let mut list = vec![mk("old", 100), mk("newest", 300), mk("mid", 200)];
        sort_local_tracks(&mut list, &HashMap::new());
        let names: Vec<&str> = list.iter().map(|t| t.path.as_str()).collect();
        assert_eq!(names, vec!["newest", "mid", "old"]);

        // 手动排序: b 在 c 前, 新添加的 n 没被拖过 -> 排最上面
        let mut order = HashMap::new();
        order.insert("b".to_string(), 0i64);
        order.insert("c".to_string(), 1i64);
        order.insert("a".to_string(), 2i64);
        let mut list = vec![mk("a", 100), mk("b", 200), mk("c", 300), mk("n", 400)];
        sort_local_tracks(&mut list, &order);
        let names: Vec<&str> = list.iter().map(|t| t.path.as_str()).collect();
        assert_eq!(names, vec!["n", "b", "c", "a"]);
    }
}
