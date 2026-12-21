//! QQ 音乐歌单导入
//!
//! 接口 (2026-12 实测):
//!   自建歌单: GET c.y.qq.com/rsc/fcgi-bin/fcg_user_created_diss?hostuin={uin}
//!             -> data.disslist[{diss_name, tid, song_cnt, diss_cover}]
//!   收藏歌单: GET c.y.qq.com/fav/fcgi-bin/fcg_get_profile_order_asset.fcg
//!             ?ct=20&cid=205360956&userid={uin}&reqtype=3
//!             需要 Cookie: uin=o{uin}; qm_keyst={authst}; qqmusic_key={authst}
//!             -> data.cdlist[{dissname, dissid, songnum, logo}]
//!   歌单详情: POST musicu.fcg music.srfDissInfo.DissInfo / CgiGetDiss
//!             param {disstid, dirid:0, tag:1, song_begin:0, song_num:100}
//!             -> data.songlist[] 含 file.media_mid / size_*

use crate::api::{musicu_post, parse_song, Song};
use crate::download::{download_and_unlock, no_progress, sanitize_filename};
use crate::playlist;
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

pub(crate) const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
const REFERER: &str = "https://y.qq.com/portal/profile.html";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QqPlaylist {
    /// 歌单 id (自建用 tid, 收藏用 dissid)
    pub id: String,
    pub name: String,
    pub cover: String,
    pub song_count: i64,
    /// created | fav
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportResult {
    pub playlist_id: i64,
    pub name: String,
    pub total: i64,
    pub covers_saved: i64,
    /// 歌单封面本地路径 (下载失败为空)
    pub cover_path: String,
}

fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .tcp_nodelay(true)
        .build()
        .map_err(|e| e.to_string())
}

/// 从可能带 JSONP 的响应里截出 JSON 对象
fn slice_json(text: &str) -> &str {
    let s = text.find('{');
    let e = text.rfind('}');
    match (s, e) {
        (Some(a), Some(b)) if b > a => &text[a..=b],
        _ => text,
    }
}

/// 去掉封面 URL 上的缩放参数 (?imageView2/... / ?n=...)
fn clean_cover(url: &str) -> String {
    let u = url.split('?').next().unwrap_or(url).trim();
    u.to_string()
}

/// 拉取我的歌单 (自建 + 收藏)
pub async fn fetch_my_playlists(
    authst: &str,
    uin: &str,
) -> Result<Vec<QqPlaylist>, String> {
    let c = http()?;
    let cookie = format!("uin=o{}; qm_keyst={}; qqmusic_key={}", uin, authst, authst);
    let mut out: Vec<QqPlaylist> = Vec::new();

    // ---- 自建歌单 ----
    let url = format!(
        "https://c.y.qq.com/rsc/fcgi-bin/fcg_user_created_diss?hostuin={}&sin=0&size=200&format=json",
        uin
    );
    let resp = c
        .get(&url)
        .header("User-Agent", UA)
        .header("Referer", REFERER)
        .header("Cookie", cookie.clone())
        .send()
        .await
        .map_err(|e| format!("获取自建歌单失败: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("获取自建歌单失败: HTTP {}", resp.status()));
    }
    let text = resp.text().await.map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(slice_json(&text))
        .map_err(|e| format!("自建歌单解析失败: {}", e))?;

    if let Some(list) = v["data"]["disslist"].as_array() {
        for x in list {
            let tid = x["tid"].as_i64().unwrap_or(0);
            // tid=0 是老式 dirid 歌单 (如 QZone 背景音乐), 无法用 DissInfo 取详情
            if tid <= 0 {
                continue;
            }
            out.push(QqPlaylist {
                id: tid.to_string(),
                name: x["diss_name"].as_str().unwrap_or("未命名歌单").to_string(),
                cover: clean_cover(x["diss_cover"].as_str().unwrap_or("")),
                song_count: x["song_cnt"].as_i64().unwrap_or(0),
                kind: "created".to_string(),
            });
        }
    }

    // ---- 收藏歌单 ----
    let url = format!(
        "https://c.y.qq.com/fav/fcgi-bin/fcg_get_profile_order_asset.fcg?ct=20&cid=205360956&userid={}&reqtype=3&sin=0&size=100&g_tk=5381&format=json",
        uin
    );
    match c
        .get(&url)
        .header("User-Agent", UA)
        .header("Referer", REFERER)
        .header("Cookie", cookie)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(text) = resp.text().await {
                if let Ok(v) = serde_json::from_str::<Value>(slice_json(&text)) {
                    if let Some(list) = v["data"]["cdlist"].as_array() {
                        for x in list {
                            let id = x["dissid"].as_i64().unwrap_or(0);
                            let id = if id > 0 {
                                id
                            } else {
                                x["dissid"]
                                    .as_str()
                                    .and_then(|s| s.parse::<i64>().ok())
                                    .unwrap_or(0)
                            };
                            if id <= 0 {
                                continue;
                            }
                            out.push(QqPlaylist {
                                id: id.to_string(),
                                name: x["dissname"]
                                    .as_str()
                                    .unwrap_or("未命名歌单")
                                    .to_string(),
                                cover: clean_cover(x["logo"].as_str().unwrap_or("")),
                                song_count: x["songnum"].as_i64().unwrap_or(0),
                                kind: "fav".to_string(),
                            });
                        }
                    }
                }
            }
        }
        _ => {
            // 收藏歌单拿不到不影响自建歌单导入
        }
    }

    // 去重/纠正分类: 同时出现在收藏列表里的歌单, 从「我创建的」里剔除
    // (fcg_user_created_diss 会把部分收藏歌单也带出来, 导致列表里混入别人的歌单)
    let fav_ids: std::collections::HashSet<String> = out
        .iter()
        .filter(|p| p.kind == "fav")
        .map(|p| p.id.clone())
        .collect();
    if !fav_ids.is_empty() {
        out.retain(|p| p.kind != "created" || !fav_ids.contains(&p.id));
    }

    Ok(out)
}

/// 列出我的 QQ 音乐歌单 (自建 + 收藏)
#[tauri::command(rename = "list_qq_playlists")]
pub async fn list_qq_playlists_cmd(
    authst: String,
    uin: String,
) -> Result<Vec<QqPlaylist>, String> {
    fetch_my_playlists(&authst, &uin).await
}

/// 拉取歌单详情 (含 file.media_mid)
pub async fn fetch_playlist_songs(
    disstid: &str,
    authst: &str,
    uin: &str,
) -> Result<(String, Vec<Song>), String> {
    let body = json!({
        "comm": {
            "authst": authst,
            "ct": "19",
            "cv": "1859",
            "uin": uin,
            "tmeLoginType": "3",
            "format": "json",
        },
        "req_1": {
            "module": "music.srfDissInfo.DissInfo",
            "method": "CgiGetDiss",
            "param": {
                "disstid": disstid.parse::<i64>().unwrap_or(0),
                "dirid": 0,
                "tag": 1,
                "song_begin": 0,
                "song_num": 500,
                "userinfo": 1,
                "orderlist": 1,
            },
        },
    });

    let resp = musicu_post(&body).await?;
    let req = &resp["req_1"];
    let code = req["code"].as_i64().unwrap_or(-1);
    if code != 0 {
        return Err(format!("获取歌单详情失败: code={}", code));
    }
    let data = &req["data"];
    let dir_name = data["dirinfo"]["title"]
        .as_str()
        .or_else(|| data["dirinfo"]["dissname"].as_str())
        .unwrap_or("QQ 音乐歌单")
        .to_string();

    let songs = data["songlist"]
        .as_array()
        .map(|arr| arr.iter().map(parse_song).collect::<Vec<_>>())
        .unwrap_or_default();

    Ok((dir_name, songs))
}

/// 下载单张封面到 covers/ 目录 (失败返回 None)
pub(crate) async fn fetch_cover(
    client: &reqwest::Client,
    url: &str,
    dir: &Path,
    stem: &str,
) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    let resp = client
        .get(url)
        .header("User-Agent", UA)
        .header("Referer", "https://y.qq.com/")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let b = resp.bytes().await.ok()?;
    if b.len() < 1024 {
        return None;
    }
    let p = dir.join(format!("{}.jpg", stem));
    std::fs::write(&p, &b).ok()?;
    Some(p.to_string_lossy().to_string())
}

/// 导入 QQ 音乐歌单: 建歌单 + 下封面 + 写入未下载占位曲目
#[tauri::command(rename = "import_qq_playlist")]
pub async fn import_qq_playlist_cmd(
    app: tauri::AppHandle,
    qq_id: String,
    cover_url: String,
    authst: String,
    uin: String,
    output_dir: String,
    quality: i32,
) -> Result<ImportResult, String> {
    let (remote_name, songs) = fetch_playlist_songs(&qq_id, &authst, &uin).await?;
    if songs.is_empty() {
        return Err("这个歌单里没有歌曲".to_string());
    }

    // 建本地歌单
    let pid = playlist::create_with_source(&app, &remote_name, "qq")?;

    // 封面目录
    let base = if output_dir.trim().is_empty() {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\".to_string());
        std::path::PathBuf::from(home).join("Music")
    } else {
        std::path::PathBuf::from(output_dir.trim())
    };
    let cover_dir = base.join("covers");
    std::fs::create_dir_all(&cover_dir)
        .map_err(|e| format!("创建封面目录失败: {}", e))?;

    let client = http()?;
    let mut covers = 0i64;

    // 歌单封面: 优先用列表接口给的 cover_url, 失败再用首曲专辑封面兜底
    let mut playlist_cover = String::new();
    let stem_pl = format!("_playlist_{}", pid);
    if !cover_url.trim().is_empty() {
        if let Some(p) = fetch_cover(&client, cover_url.trim(), &cover_dir, &stem_pl).await {
            playlist_cover = p;
            covers += 1;
        }
    }
    if playlist_cover.is_empty() {
        if let Some(first) = songs.first() {
            let url = format!(
                "https://y.qq.com/music/photo_new/T002R500x500M000{}.jpg",
                first.album.mid
            );
            if let Some(p) = fetch_cover(&client, &url, &cover_dir, &stem_pl).await {
                playlist_cover = p;
                covers += 1;
            }
        }
    }
    if !playlist_cover.is_empty() {
        let _ = playlist::set_cover(&app, pid, Some(&playlist_cover));
    }

    // 逐首封面: 4 路并发 (275 首串行太慢)
    let mut results: Vec<(usize, Option<String>)> = stream::iter(0..songs.len())
        .map(|i| {
            let client = client.clone();
            let cover_dir = cover_dir.clone();
            let album_mid = songs[i].album.mid.clone();
            let singer = songs[i]
                .singer
                .iter()
                .map(|x| x.name.clone())
                .collect::<Vec<_>>()
                .join("、");
            let title = songs[i].name.clone();
            async move {
                let stem = sanitize_filename(&format!("{} - {}", singer, title));
                let url = format!(
                    "https://y.qq.com/music/photo_new/T002R500x500M000{}.jpg",
                    album_mid
                );
                let c = fetch_cover(&client, &url, &cover_dir, &stem).await;
                (i, c)
            }
        })
        .buffer_unordered(4)
        .collect()
        .await;
    results.sort_by_key(|(i, _)| *i);
    let mut covers_vec: Vec<Option<String>> = vec![None; songs.len()];
    for (i, c) in results {
        if c.is_some() {
            covers += 1;
        }
        covers_vec[i] = c;
    }

    // 按所选音质记录预估格式与大小 (未下载时列表也有内容可显示)
    let q = crate::download::Quality::from_code(quality);
    for (i, s) in songs.iter().enumerate() {
        let singer = s
            .singer
            .iter()
            .map(|x| x.name.clone())
            .collect::<Vec<_>>()
            .join("、");
        let hint_size = match q {
            crate::download::Quality::Flac => s.file.size_flac,
            crate::download::Quality::Ogg320 | crate::download::Quality::Mp3_320 => {
                s.file.size_320mp3
            }
            crate::download::Quality::Ogg192 => s.file.size_192ogg,
            crate::download::Quality::Mp3_128 => s.file.size_128mp3,
        };
        // 本地已有同曲 (sha256 身份键命中) -> 直接标记已下载, 不用再下
        let local_hit = crate::library::find_by_key(
            &app,
            &crate::library::song_key(&singer, &s.name),
        );
        if let Some((lp, lsz, lf)) = &local_hit {
            crate::library::set_local_source(&app, lp, "qq");
            let _ = playlist::mark_track_downloaded(
                &app, pid, &s.mid, lp, None, None, lf, *lsz,
            );
        }
        let _ = playlist::insert_pending_track(
            &app,
            pid,
            &s.mid,
            &s.file.media_mid,
            &s.album.mid,
            &s.name,
            &singer,
            covers_vec[i].as_deref(),
            q.ext(),
            hint_size,
            "qq",
        );
    }

    Ok(ImportResult {
        playlist_id: pid,
        name: remote_name,
        total: songs.len() as i64,
        covers_saved: covers,
        cover_path: playlist_cover,
    })
}

// ---------------- 批量下载未下载曲目 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct BatchSummary {
    pub total: i64,
    pub ok: i64,
    pub failed: i64,
    pub errors: Vec<String>,
}

#[derive(Clone, Serialize)]
struct BatchProgress {
    playlist_id: i64,
    index: i64,
    total: i64,
    title: String,
    ok: bool,
    message: String,
}

/// 批量下载歌单里未下载的曲目 (串行, 边下边发进度事件)
#[tauri::command(rename = "download_playlist_tracks")]
pub async fn download_playlist_tracks_cmd(
    app: tauri::AppHandle,
    playlist_id: i64,
    quality: i32,
    authst: String,
    uin: String,
    output_dir: String,
    save_cover: bool,
    music_u: String,
    netease_quality: i32,
) -> Result<BatchSummary, String> {
    use tauri::Emitter;

    let pending = playlist::pending_tracks(&app, playlist_id)?;
    let total = pending.len() as i64;
    if total == 0 {
        return Ok(BatchSummary {
            total: 0,
            ok: 0,
            failed: 0,
            errors: vec![],
        });
    }

    let mut ok = 0i64;
    let mut failed = 0i64;
    let mut errors: Vec<String> = Vec::new();

    for (i, t) in pending.iter().enumerate() {
        let songmid = match &t.songmid {
            Some(s) if !s.is_empty() => s.clone(),
            _ => {
                failed += 1;
                errors.push(format!("{}: 缺少 songmid", t.title));
                continue;
            }
        };
        let media_mid = t.media_mid.clone().unwrap_or_default();
        let album_mid = t.album_mid.clone().unwrap_or_default();

        let _ = app.emit(
            "playlist-download-progress",
            BatchProgress {
                playlist_id,
                index: i as i64 + 1,
                total,
                title: t.title.clone(),
                ok: true,
                message: "下载中…".to_string(),
            },
        );

        // 按曲目来源分发: 网易云明文直链 / QQ 加密容器解密
        let res = if t.source == "netease" {
            crate::netease::download(
                &music_u,
                songmid.parse::<i64>().unwrap_or(0),
                &t.title,
                &t.artist,
                "",
                netease_quality,
                &output_dir,
                save_cover,
                no_progress(),
            )
            .await
        } else {
            download_and_unlock(
                songmid.clone(),
                media_mid,
                t.title.clone(),
                t.artist.clone(),
                album_mid,
                save_cover,
                output_dir.clone(),
                authst.clone(),
                uin.clone(),
                quality,
                no_progress(),
            )
            .await
        };

        match res {
            Ok(r) => {
                let size = std::fs::metadata(&r.output_path)
                    .map(|m| m.len() as i64)
                    .unwrap_or(0);
                crate::library::set_local_source(&app, &r.output_path, &t.source);
                let _ = playlist::mark_track_downloaded(
                    &app,
                    playlist_id,
                    &songmid,
                    &r.output_path,
                    if r.cover_path.is_empty() {
                        None
                    } else {
                        Some(r.cover_path.as_str())
                    },
                    if r.lyric_path.is_empty() {
                        None
                    } else {
                        Some(r.lyric_path.as_str())
                    },
                    &r.format,
                    size,
                );
                ok += 1;
                let _ = app.emit(
                    "playlist-download-progress",
                    BatchProgress {
                        playlist_id,
                        index: i as i64 + 1,
                        total,
                        title: t.title.clone(),
                        ok: true,
                        message: r.message,
                    },
                );
            }
            Err(e) => {
                failed += 1;
                errors.push(format!("{}: {}", t.title, e));
                let _ = app.emit(
                    "playlist-download-progress",
                    BatchProgress {
                        playlist_id,
                        index: i as i64 + 1,
                        total,
                        title: t.title.clone(),
                        ok: false,
                        message: e,
                    },
                );
            }
        }
    }

    Ok(BatchSummary {
        total,
        ok,
        failed,
        errors,
    })
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::grab_login_state;

    /// 真实接口验证: 列出我的歌单 (自建+收藏) 并拉取「纯音乐」详情
    /// cargo test --lib test_real_fetch_playlists -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn test_real_fetch_playlists() {
        let st = grab_login_state();
        if !st.found {
            println!("跳过: {}", st.message);
            return;
        }

        let lists = fetch_my_playlists(&st.authst, &st.uin)
            .await
            .expect("拉歌单失败");
        println!("共 {} 个歌单", lists.len());
        for l in &lists {
            println!(
                "  [{}] {:<16} {:>4} 首  cover={}",
                l.kind,
                l.name,
                l.song_count,
                if l.cover.is_empty() { "(无)" } else { "有" }
            );
        }
        assert!(!lists.is_empty(), "应至少有一个歌单");
        assert!(lists.iter().any(|l| l.kind == "created"), "应有自建歌单");

        // 纯音乐
        let target = lists
            .iter()
            .find(|l| l.name.contains("纯音乐"))
            .expect("没有找到「纯音乐」歌单");
        let (name, songs) = fetch_playlist_songs(&target.id, &st.authst, &st.uin)
            .await
            .expect("拉详情失败");
        println!("
「{}」{} 首:", name, songs.len());
        for s in songs.iter().take(6) {
            println!(
                "  - {:<38} media_mid={:<16} album={}",
                s.name, s.file.media_mid, s.album.mid
            );
        }
        assert!(!songs.is_empty(), "歌单应有歌曲");
        assert!(
            songs.iter().all(|s| !s.file.media_mid.is_empty()),
            "每首歌都必须有 media_mid 才能下载"
        );
        assert!(
            songs.iter().all(|s| !s.mid.is_empty() && !s.album.mid.is_empty()),
            "songmid / albummid 不应为空"
        );
    }
}
