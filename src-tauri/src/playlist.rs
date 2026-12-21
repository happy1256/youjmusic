//! 歌单数据库 (SQLite, 存 app data 目录)
//!
//! 表结构:
//!   playlist        (id, name, created_at)
//!   playlist_track  (id, playlist_id, path, title, artist, cover, added_at)
//!
//! 曲目用【本地文件路径】做唯一标识, 同一歌单内不重复。

use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

#[derive(Debug, Clone, Serialize)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub track_count: i64,
    pub created_at: i64,
    /// 最终封面: 自定义优先, 否则取最新加入曲目的封面 (可为 None)
    pub cover: Option<String>,
    /// 来源: qq | netease | mixed
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistTrack {
    pub id: i64,
    pub playlist_id: i64,
    /// 本地文件路径; 未下载时为占位 `qq:<songmid>`
    pub path: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<String>,
    pub added_at: i64,
    /// 是否已下载到本地 (1 已下载 / 0 仅占位)
    pub downloaded: bool,
    /// 歌曲 MID (QQ 音乐)
    pub songmid: Option<String>,
    pub media_mid: Option<String>,
    pub album_mid: Option<String>,
    /// 本地歌词路径 (已下载且有歌词时)
    /// 来源: qq | netease
    pub source: String,
    pub lyric: Option<String>,
    /// 音频格式 (flac/ogg/mp3…)
    pub format: Option<String>,
    /// 文件大小 (字节, 0 表示未知/未下载)
    pub size: i64,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn db_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("取数据目录失败: {}", e))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建数据目录失败: {}", e))?;
    Ok(dir.join("library.db"))
}

/// 打开连接并确保表存在
fn open(app: &tauri::AppHandle) -> Result<Connection, String> {
    let p = db_path(app)?;
    let conn = Connection::open(&p).map_err(|e| format!("打开数据库失败: {}", e))?;
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        CREATE TABLE IF NOT EXISTS playlist (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            name       TEXT    NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS playlist_track (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            playlist_id INTEGER NOT NULL,
            path        TEXT    NOT NULL,
            title       TEXT    NOT NULL,
            artist      TEXT    NOT NULL DEFAULT '',
            cover       TEXT,
            added_at    INTEGER NOT NULL,
            UNIQUE(playlist_id, path)
        );
        CREATE INDEX IF NOT EXISTS idx_track_playlist ON playlist_track(playlist_id);
        "#,
    )
    .map_err(|e| format!("建表失败: {}", e))?;

    // 兼容旧库: 补 cover 列 (歌单自定义封面)
    ensure_column(&conn, "playlist", "cover", "TEXT")?;
    // 兼容旧库: 曲目排序字段, 首次回填成 id (近似加入顺序)
    ensure_column(&conn, "playlist_track", "sort_order", "INTEGER")?;
    // 未下载曲目占位所需字段 (旧数据默认已下载)
    ensure_column(&conn, "playlist_track", "songmid", "TEXT")?;
    ensure_column(&conn, "playlist_track", "media_mid", "TEXT")?;
    ensure_column(&conn, "playlist_track", "album_mid", "TEXT")?;
    ensure_column(&conn, "playlist_track", "downloaded", "INTEGER NOT NULL DEFAULT 1")?;
    ensure_column(&conn, "playlist_track", "lyric", "TEXT")?;
    ensure_column(&conn, "playlist_track", "format", "TEXT")?;
    ensure_column(&conn, "playlist_track", "file_size", "INTEGER")?;
    ensure_column(&conn, "playlist_track", "source", "TEXT")?;
    ensure_column(&conn, "playlist", "source", "TEXT")?;
    ensure_column(&conn, "playlist", "sort_order", "INTEGER")?;
    conn.execute(
        "UPDATE playlist_track SET sort_order = id WHERE sort_order IS NULL",
        [],
    )
    .map_err(|e| format!("回填排序失败: {}", e))?;
    Ok(conn)
}

/// 表缺列时补上 (幂等)
fn ensure_column(conn: &Connection, table: &str, col: &str, ty: &str) -> Result<(), String> {
    let mut exists = false;
    {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({})", table))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(|e| e.to_string())?;
        for name in rows {
            if name.map_err(|e| e.to_string())? == col {
                exists = true;
                break;
            }
        }
    }
    if !exists {
        conn.execute(&format!("ALTER TABLE {} ADD COLUMN {} {}", table, col, ty), [])
            .map_err(|e| format!("加列 {}.{} 失败: {}", table, col, e))?;
    }
    Ok(())
}

// ---------------- 歌单 ----------------

#[tauri::command(rename = "list_playlists")]
pub fn list_playlists_cmd(app: tauri::AppHandle) -> Result<Vec<Playlist>, String> {
    let conn = open(&app)?;
    let mut stmt = conn
        .prepare(
            "SELECT p.id, p.name, p.created_at,
                    (SELECT COUNT(*) FROM playlist_track t WHERE t.playlist_id = p.id),
                    COALESCE(
                      p.cover,
                      (SELECT t.cover FROM playlist_track t
                        WHERE t.playlist_id = p.id AND t.cover IS NOT NULL
                        ORDER BY t.added_at DESC, t.id DESC LIMIT 1)
                    ),
                    COALESCE(p.source, 'qq'),
                    (SELECT t.cover FROM playlist_track t
                      WHERE t.playlist_id = p.id AND t.cover IS NOT NULL
                      ORDER BY COALESCE(t.sort_order, 0) ASC, t.id ASC LIMIT 1)
             FROM playlist p
             ORDER BY COALESCE(p.sort_order, 0) ASC, p.created_at ASC, p.id ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            let own: Option<String> = r.get(4)?;
            let first: Option<String> = r.get(6)?;
            // 封面: 自定义封面文件存在才用, 否则一律用第一首曲目的封面
            let cover = match own {
                Some(c) if std::path::Path::new(&c).exists() => Some(c),
                _ => first,
            };
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
                track_count: r.get(3)?,
                cover,
                source: r.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

/// 设置歌单自定义封面; 传 None 则恢复为「最新曲目封面」
#[tauri::command(rename = "set_playlist_cover")]
pub fn set_playlist_cover_cmd(
    app: tauri::AppHandle,
    id: i64,
    cover: Option<String>,
) -> Result<(), String> {
    let conn = open(&app)?;
    conn.execute(
        "UPDATE playlist SET cover = ?1 WHERE id = ?2",
        params![cover, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command(rename = "create_playlist")]
pub fn create_playlist_cmd(app: tauri::AppHandle, name: String) -> Result<i64, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("歌单名称不能为空".into());
    }
    let conn = open(&app)?;
    conn.execute(
        "INSERT INTO playlist (name, created_at) VALUES (?1, ?2)",
        params![name, now()],
    )
    .map_err(|e| format!("创建歌单失败: {}", e))?;
    Ok(conn.last_insert_rowid())
}

#[tauri::command(rename = "rename_playlist")]
pub fn rename_playlist_cmd(
    app: tauri::AppHandle,
    id: i64,
    name: String,
) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("歌单名称不能为空".into());
    }
    let conn = open(&app)?;
    conn.execute(
        "UPDATE playlist SET name = ?1 WHERE id = ?2",
        params![name, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command(rename = "delete_playlist")]
pub fn delete_playlist_cmd(app: tauri::AppHandle, id: i64) -> Result<(), String> {
    let conn = open(&app)?;
    conn.execute("DELETE FROM playlist_track WHERE playlist_id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM playlist WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ---------------- 歌单曲目 ----------------

#[tauri::command(rename = "list_playlist_tracks")]
pub fn list_playlist_tracks_cmd(
    app: tauri::AppHandle,
    playlist_id: i64,
) -> Result<Vec<PlaylistTrack>, String> {
    let conn = open(&app)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, playlist_id, path, title, artist, cover, added_at,
                    COALESCE(downloaded, 1), songmid, media_mid, album_mid,
                    lyric, format, COALESCE(file_size, 0), COALESCE(source, 'qq')
             FROM playlist_track WHERE playlist_id = ?1
             ORDER BY sort_order ASC, id ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![playlist_id], |r| {
            Ok(PlaylistTrack {
                id: r.get(0)?,
                playlist_id: r.get(1)?,
                path: r.get(2)?,
                title: r.get(3)?,
                artist: r.get(4)?,
                cover: r.get(5)?,
                added_at: r.get(6)?,
                downloaded: r.get::<_, i64>(7)? != 0,
                songmid: r.get(8)?,
                media_mid: r.get(9)?,
                album_mid: r.get(10)?,
                lyric: r.get(11)?,
                format: r.get(12)?,
                size: r.get(13)?,
                source: r.get(14)?,
            })
        })
        .map_err(|e| e.to_string())?;

    let mut out: Vec<PlaylistTrack> = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(stmt);

    // 兼容旧数据: 已下载但缺 lyric / format / file_size 的, 现场从磁盘补齐
    let mut lyric_fixes: Vec<(i64, String)> = Vec::new();
    let mut meta_fixes: Vec<(i64, Option<String>, i64)> = Vec::new();

    for t in out.iter_mut() {
        if !t.downloaded {
            continue;
        }

        if t.lyric.is_none() {
            if let Some(l) = crate::library::find_lyric_of(&t.path) {
                lyric_fixes.push((t.id, l.clone()));
                t.lyric = Some(l);
            }
        }

        if t.size == 0 || t.format.is_none() {
            let p = std::path::Path::new(&t.path);
            if let Ok(m) = std::fs::metadata(p) {
                if t.size == 0 {
                    t.size = m.len() as i64;
                }
            }
            if t.format.is_none() {
                if let Some(e) = p.extension().and_then(|x| x.to_str()) {
                    t.format = Some(e.to_lowercase());
                }
            }
            meta_fixes.push((t.id, t.format.clone(), t.size));
        }
    }

    if !lyric_fixes.is_empty() || !meta_fixes.is_empty() {
        if let Ok(conn2) = open(&app) {
            for (id, l) in &lyric_fixes {
                let _ = conn2.execute(
                    "UPDATE playlist_track SET lyric = ?1 WHERE id = ?2",
                    params![l, id],
                );
            }
            for (id, f, s) in &meta_fixes {
                let _ = conn2.execute(
                    "UPDATE playlist_track
                        SET format = COALESCE(?1, format),
                            file_size = CASE WHEN ?2 > 0 THEN ?2 ELSE file_size END
                      WHERE id = ?3",
                    params![f, s, id],
                );
            }
        }
    }

    Ok(out)
}

/// 添加曲目; 已存在则忽略 (UNIQUE 约束)
#[tauri::command(rename = "add_track_to_playlist")]
pub fn add_track_to_playlist_cmd(
    app: tauri::AppHandle,
    playlist_id: i64,
    path: String,
    title: String,
    artist: String,
    cover: Option<String>,
) -> Result<bool, String> {
    let conn = open(&app)?;
    // 新歌置顶: 取当前最小排序值 - 1 (分两步, 避免同表子查询)
    let top: i64 = conn
        .query_row(
            "SELECT COALESCE(MIN(sort_order), 0) - 1 FROM playlist_track WHERE playlist_id = ?1",
            params![playlist_id],
            |r| r.get(0),
        )
        .unwrap_or(-1);
    let n = conn
        .execute(
            "INSERT OR IGNORE INTO playlist_track
             (playlist_id, path, title, artist, cover, added_at, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![playlist_id, path, title, artist, cover, now(), top],
        )
        .map_err(|e| format!("添加失败: {}", e))?;
    Ok(n > 0)
}

#[tauri::command(rename = "remove_track_from_playlist")]
pub fn remove_track_from_playlist_cmd(app: tauri::AppHandle, track_id: i64) -> Result<(), String> {
    let conn = open(&app)?;
    conn.execute("DELETE FROM playlist_track WHERE id = ?1", params![track_id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 下载目录迁移后改写库里的绝对路径
pub fn migrate_paths(app: &tauri::AppHandle, from: &str, to: &str) -> Result<(), String> {
    let conn = open(app)?;
    for col in ["path", "cover", "lyric"] {
        let sql = format!(
            "UPDATE playlist_track SET {c} = REPLACE({c}, ?1, ?2) WHERE {c} LIKE ?3",
            c = col
        );
        let _ = conn.execute(&sql, params![from, to, format!("%{}%", from)]);
    }
    // 歌单自定义封面也在这张表上 (之前漏了, 迁移后歌单卡片封面丢失)
    let _ = conn.execute(
        "UPDATE playlist SET cover = REPLACE(cover, ?1, ?2) WHERE cover LIKE ?3",
        params![from, to, format!("%{}%", from)],
    );
    Ok(())
}

// ---------------- 供导入流程复用的内部接口 ----------------

/// 创建歌单 (不校验重名)
pub fn create(app: &tauri::AppHandle, name: &str) -> Result<i64, String> {
    create_with_source(app, name, "qq")
}

/// 建歌单并标记来源
pub fn create_with_source(
    app: &tauri::AppHandle,
    name: &str,
    source: &str,
) -> Result<i64, String> {
    let conn = open(app)?;
    conn.execute(
        "INSERT INTO playlist (name, created_at, source, sort_order)
         VALUES (?1, ?2, ?3,
                 (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM playlist))",
        params![name.trim(), now(), source],
    )
    .map_err(|e| format!("创建歌单失败: {}", e))?;
    Ok(conn.last_insert_rowid())
}

/// 设置歌单封面 (内部)
pub fn set_cover(app: &tauri::AppHandle, id: i64, cover: Option<&str>) -> Result<(), String> {
    let conn = open(app)?;
    conn.execute(
        "UPDATE playlist SET cover = ?1 WHERE id = ?2",
        params![cover, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 插入「未下载」占位曲目: path 用 `qq:<songmid>`, downloaded=0
pub fn insert_pending_track(
    app: &tauri::AppHandle,
    playlist_id: i64,
    songmid: &str,
    media_mid: &str,
    album_mid: &str,
    title: &str,
    artist: &str,
    cover: Option<&str>,
    format: &str,
    size: i64,
    source: &str,
) -> Result<bool, String> {
    let conn = open(app)?;
    let path = format!("{}:{}", source, songmid);
    let n = conn
        .execute(
            "INSERT OR IGNORE INTO playlist_track
             (playlist_id, path, title, artist, cover, added_at, sort_order,
              songmid, media_mid, album_mid, downloaded, format, file_size, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6,
                     (SELECT COALESCE(MAX(sort_order), 0) + 1
                        FROM playlist_track WHERE playlist_id = ?1),
                     ?7, ?8, ?9, 0, ?10, ?11, ?12)",
            params![
                playlist_id, path, title, artist, cover, now(),
                songmid, media_mid, album_mid, format, size, source
            ],
        )
        .map_err(|e| format!("插入曲目失败: {}", e))?;
    Ok(n > 0)
}

/// 曲目下载完成: 回填真实路径/封面并标记已下载
pub fn mark_track_downloaded(
    app: &tauri::AppHandle,
    playlist_id: i64,
    songmid: &str,
    real_path: &str,
    cover: Option<&str>,
    lyric: Option<&str>,
    format: &str,
    size: i64,
) -> Result<(), String> {
    let conn = open(app)?;
    // 批量下载时两首同名/同版本歌曲会落到同一个输出文件名, 直接 UPDATE 会撞
    // UNIQUE(playlist_id, path); 用 OR REPLACE 合并成一条, 不再抛 constraint 错误
    conn.execute(
        "UPDATE OR REPLACE playlist_track
            SET path = ?1,
                cover = COALESCE(?2, cover),
                lyric = COALESCE(?3, lyric),
                format = ?4,
                file_size = ?5,
                downloaded = 1
          WHERE playlist_id = ?6 AND songmid = ?7",
        params![real_path, cover, lyric, format, size, playlist_id, songmid],
    )
    .map_err(|e| format!("更新曲目状态失败: {}", e))?;
    Ok(())
}

/// 单曲下载完成后回填状态 (前端单曲下载用)
#[tauri::command(rename = "mark_playlist_track_downloaded")]
pub fn mark_playlist_track_downloaded_cmd(
    app: tauri::AppHandle,
    playlist_id: i64,
    songmid: String,
    path: String,
    cover: Option<String>,
    lyric: Option<String>,
    format: String,
    size: i64,
) -> Result<(), String> {
    mark_track_downloaded(
        &app,
        playlist_id,
        &songmid,
        &path,
        cover.as_deref(),
        lyric.as_deref(),
        &format,
        size,
    )
}

/// 未下载曲目 (批量下载用)
pub fn pending_tracks(
    app: &tauri::AppHandle,
    playlist_id: i64,
) -> Result<Vec<PlaylistTrack>, String> {
    let conn = open(app)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, playlist_id, path, title, artist, cover, added_at,
                    COALESCE(downloaded, 1), songmid, media_mid, album_mid,
                    lyric, format, COALESCE(file_size, 0), COALESCE(source, 'qq')
               FROM playlist_track
              WHERE playlist_id = ?1 AND COALESCE(downloaded, 1) = 0
              ORDER BY sort_order ASC, id ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![playlist_id], |r| {
            Ok(PlaylistTrack {
                id: r.get(0)?,
                playlist_id: r.get(1)?,
                path: r.get(2)?,
                title: r.get(3)?,
                artist: r.get(4)?,
                cover: r.get(5)?,
                added_at: r.get(6)?,
                downloaded: r.get::<_, i64>(7)? != 0,
                songmid: r.get(8)?,
                media_mid: r.get(9)?,
                album_mid: r.get(10)?,
                lyric: r.get(11)?,
                format: r.get(12)?,
                size: r.get(13)?,
                source: r.get(14)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let out: Result<Vec<_>, _> = rows.collect();
    out.map_err(|e| e.to_string())
}

/// 歌单列表拖拽排序 (按传入 id 顺序写 sort_order)
#[tauri::command(rename = "reorder_playlists")]
pub fn reorder_playlists_cmd(app: tauri::AppHandle, ids: Vec<i64>) -> Result<(), String> {
    let mut conn = open(&app)?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("开启事务失败: {}", e))?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE playlist SET sort_order = ?1 WHERE id = ?2",
            params![i as i64 + 1, id],
        )
        .map_err(|e| format!("更新歌单排序失败: {}", e))?;
    }
    tx.commit().map_err(|e| format!("提交歌单排序失败: {}", e))?;
    Ok(())
}

/// 按传入顺序重写歌单内曲目排序 (拖拽后调用, 永久生效)
#[tauri::command(rename = "reorder_playlist_tracks")]
pub fn reorder_playlist_tracks_cmd(
    app: tauri::AppHandle,
    playlist_id: i64,
    paths: Vec<String>,
) -> Result<(), String> {
    let mut conn = open(&app)?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("开启事务失败: {}", e))?;
    for (i, p) in paths.iter().enumerate() {
        tx.execute(
            "UPDATE playlist_track SET sort_order = ?1 WHERE playlist_id = ?2 AND path = ?3",
            params![i as i64, playlist_id, p],
        )
        .map_err(|e| format!("更新排序失败: {}", e))?;
    }
    tx.commit().map_err(|e| format!("提交排序失败: {}", e))?;
    Ok(())
}

/// 删除所有歌单中指向该路径的记录 (本地文件被删时同步调用)
pub fn delete_tracks_by_path(app: &tauri::AppHandle, path: &str) -> Result<usize, String> {
    let conn = open(app)?;
    let n = conn
        .execute("DELETE FROM playlist_track WHERE path = ?1", params![path])
        .map_err(|e| format!("清理歌单记录失败: {}", e))?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 未下载占位 -> 回填真实路径 的 SQL 行为
    #[test]
    fn test_pending_track_sql() {
        let tmp = std::env::temp_dir().join("youzi_pending_test.db");
        let _ = std::fs::remove_file(&tmp);
        let conn = Connection::open(&tmp).unwrap();
        conn.execute_batch(
            "CREATE TABLE playlist_track (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                playlist_id INTEGER NOT NULL,
                path TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL DEFAULT '',
                cover TEXT,
                added_at INTEGER NOT NULL,
                sort_order INTEGER,
                songmid TEXT,
                media_mid TEXT,
                album_mid TEXT,
                downloaded INTEGER NOT NULL DEFAULT 1,
                lyric TEXT,
                format TEXT,
                file_size INTEGER,
                UNIQUE(playlist_id, path));",
        )
        .unwrap();

        // 导入占位
        conn.execute(
            "INSERT INTO playlist_track
             (playlist_id, path, title, artist, cover, added_at, sort_order,
              songmid, media_mid, album_mid, downloaded, format, file_size)
             VALUES (1, ?1, ?2, ?3, NULL, 1,
                     (SELECT COALESCE(MAX(sort_order),0)+1 FROM playlist_track WHERE playlist_id=1),
                     ?4, ?5, ?6, 0, ?7, ?8)",
            params!["qq:00126Oby3F6dr4", "象王行", "关大洲", "00126Oby3F6dr4", "0030o38u15U5B1", "000PXHZA240uR2", "ogg", 8342210i64],
        )
        .unwrap();

        let (path, dl, fmt, size): (String, i64, Option<String>, i64) = conn
            .query_row(
                "SELECT path, downloaded, format, COALESCE(file_size,0)
                   FROM playlist_track WHERE playlist_id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(path, "qq:00126Oby3F6dr4");
        assert_eq!(dl, 0, "导入后应为未下载");
        // 未下载也要有预估格式/大小, 否则列表出现两个空占位
        assert_eq!(fmt.as_deref(), Some("ogg"), "导入应写入预估格式");
        assert!(size > 1_000_000, "导入应写入预估大小");

        // 下载完成回填
        conn.execute(
            "UPDATE playlist_track
                SET path = ?1, cover = COALESCE(?2, cover), downloaded = 1
              WHERE playlist_id = ?3 AND songmid = ?4",
            params![
                r"C:/Music/QQMusic_Unlocked/music/关大洲 - 象王行.flac",
                Some(r"C:/Music/QQMusic_Unlocked/covers/关大洲 - 象王行.jpg"),
                1,
                "00126Oby3F6dr4"
            ],
        )
        .unwrap();

        let (path2, dl2, cover): (String, i64, Option<String>) = conn
            .query_row(
                "SELECT path, downloaded, cover FROM playlist_track WHERE playlist_id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert!(path2.ends_with(".flac"), "应回填真实路径");
        assert_eq!(dl2, 1, "下载后应标记已下载");
        assert!(cover.unwrap().ends_with(".jpg"));
        let _ = std::fs::remove_file(&tmp);
    }

    /// 批量下载两首同名歌曲回填同一路径: UPDATE OR REPLACE 不应再报 UNIQUE 冲突
    #[test]
    fn test_mark_downloaded_duplicate_path() {
        let tmp = std::env::temp_dir().join("youzi_dup_path_test.db");
        let _ = std::fs::remove_file(&tmp);
        let conn = Connection::open(&tmp).unwrap();
        conn.execute_batch(
            "CREATE TABLE playlist_track (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                playlist_id INTEGER NOT NULL,
                path TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL DEFAULT '',
                cover TEXT,
                added_at INTEGER NOT NULL,
                songmid TEXT,
                downloaded INTEGER NOT NULL DEFAULT 1,
                lyric TEXT,
                format TEXT,
                file_size INTEGER,
                UNIQUE(playlist_id, path));",
        )
        .unwrap();
        // 两首不同 songmid 的占位曲目 (播放器里同一版本/同名)
        for mid in ["m1", "m2"] {
            conn.execute(
                "INSERT INTO playlist_track
                 (playlist_id, path, title, added_at, songmid, downloaded)
                 VALUES (1, ?1, '歌', 0, ?2, 0)",
                params![format!("qq:{}", mid), mid],
            )
            .unwrap();
        }
        let mark = |mid: &str| {
            conn.execute(
                "UPDATE OR REPLACE playlist_track
                    SET path = ?1, downloaded = 1, format = 'mp3'
                  WHERE playlist_id = 1 AND songmid = ?2",
                params!["C:/Music/歌手 - 歌.mp3", mid],
            )
        };
        mark("m1").expect("首次回填不应失败");
        mark("m2").expect("同名路径应合并而不是 UNIQUE 冲突");
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM playlist_track
                  WHERE playlist_id = 1 AND path = 'C:/Music/歌手 - 歌.mp3' AND downloaded = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "冲突后应只保留一条真实路径记录");
        let _ = std::fs::remove_file(&tmp);
    }

    /// 拖拽排序的 SQL 行为: 重写 sort_order 后按新顺序读回
    #[test]
    fn test_sort_order_persist() {
        use std::collections::HashMap;
        let tmp = std::env::temp_dir().join("youzi_pl_sort_test.db");
        let _ = std::fs::remove_file(&tmp);
        let conn = Connection::open(&tmp).unwrap();
        conn.execute_batch(
            "CREATE TABLE playlist_track (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                playlist_id INTEGER NOT NULL,
                path TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL DEFAULT '',
                cover TEXT,
                added_at INTEGER NOT NULL,
                sort_order INTEGER,
                UNIQUE(playlist_id, path));",
        )
        .unwrap();

        let read = |c: &Connection| -> Vec<String> {
            let mut st = c
                .prepare(
                    "SELECT path FROM playlist_track WHERE playlist_id = 1
                     ORDER BY sort_order ASC, id ASC",
                )
                .unwrap();
            st.query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .flatten()
                .collect()
        };

        // 初始加入顺序 a, b, c
        for (i, p) in ["a", "b", "c"].iter().enumerate() {
            conn.execute(
                "INSERT INTO playlist_track
                 (playlist_id, path, title, added_at, sort_order)
                 VALUES (1, ?1, ?1, 0, ?2)",
                params![p, i as i64 + 1],
            )
            .unwrap();
        }
        assert_eq!(read(&conn), vec!["a", "b", "c"]);

        // 拖成 c, a, b
        for (i, p) in ["c", "a", "b"].iter().enumerate() {
            conn.execute(
                "UPDATE playlist_track SET sort_order = ?1 WHERE playlist_id = 1 AND path = ?2",
                params![i as i64, p],
            )
            .unwrap();
        }
        assert_eq!(read(&conn), vec!["c", "a", "b"], "重排后应持久生效");

        // 模拟旧库: 重新插入一条 sort_order 为 NULL 的, 应回填成 id
        conn.execute(
            "INSERT INTO playlist_track (playlist_id, path, title, added_at)
             VALUES (1, 'd', 'd', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE playlist_track SET sort_order = id WHERE sort_order IS NULL",
            [],
        )
        .unwrap();
        let mut m = HashMap::new();
        m.insert("x", 1);
        let _ = m;
        let after = read(&conn);
        assert_eq!(after.last().unwrap(), "d", "NULL 排序应回填后仍可读");
        let _ = std::fs::remove_file(&tmp);
    }

    /// 用临时文件验证表结构与增删查逻辑 (不依赖 Tauri AppHandle)
    #[test]
    fn test_sqlite_schema_and_crud() {
        let tmp = std::env::temp_dir().join("youzi_playlist_test.db");
        let _ = std::fs::remove_file(&tmp);
        let conn = Connection::open(&tmp).unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE playlist (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, created_at INTEGER NOT NULL);
            CREATE TABLE playlist_track (
                id INTEGER PRIMARY KEY AUTOINCREMENT, playlist_id INTEGER NOT NULL,
                path TEXT NOT NULL, title TEXT NOT NULL, artist TEXT NOT NULL DEFAULT '',
                cover TEXT, added_at INTEGER NOT NULL, UNIQUE(playlist_id, path));
            "#,
        )
        .unwrap();

        conn.execute("INSERT INTO playlist (name, created_at) VALUES (?1, ?2)", params!["我的最爱", now()])
            .unwrap();
        let pid = conn.last_insert_rowid();

        conn.execute(
            "INSERT OR IGNORE INTO playlist_track (playlist_id, path, title, artist, cover, added_at) VALUES (?1,?2,?3,?4,?5,?6)",
            params![pid, r"C:\a.flac", "黄昏晓", "王心凌", None::<String>, now()],
        ).unwrap();
        // 重复添加应被忽略
        let n = conn
            .execute(
                "INSERT OR IGNORE INTO playlist_track (playlist_id, path, title, artist, cover, added_at) VALUES (?1,?2,?3,?4,?5,?6)",
                params![pid, r"C:\a.flac", "黄昏晓", "王心凌", None::<String>, now()],
            )
            .unwrap();
        assert_eq!(n, 0, "同一歌单重复路径应被忽略");

        let cnt: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM playlist_track WHERE playlist_id = ?1",
                params![pid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cnt, 1);
        let _ = std::fs::remove_file(&tmp);
    }
}
