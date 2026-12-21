//! 网易云音乐 (eapi 协议)
//!
//! - 登录态: 从 cloudmusic.exe 进程内存抓 `MUSIC_U`（实测 ~994 字符，别截断）
//! - 协议: eapi = AES-128-ECB(key `e82ckenh8dichen8`)+md5 摘要，POST
//!   `https://interface.music.163.com/eapi/<path>`，body `params=<hex>`
//! - 音质 level: standard / exhigh / lossless / hires / jyeffect
//! - 下载链接是明文 mp3/flac，**无需解密**（与 QQ 的 mflac/mgg 不同）

use crate::api::{Album, Singer, Song, SongFile};
use aes::cipher::{BlockEncrypt, KeyInit};
use aes::Aes128;
use md5::{Digest, Md5};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const UA: &str = "NeteaseMusic/3.1.44.205670(205670);Dalvik/2.1.0 (Linux; U; Android 14)";
const EAPI_KEY: &[u8; 16] = b"e82ckenh8dichen8";
const EAPI_HOST: &str = "https://interface.music.163.com";

// ---------------- 登录态 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct NeLogin {
    pub found: bool,
    pub nickname: String,
    pub user_id: i64,
    /// 0 无 VIP / 110 黑胶VIP / 11 音乐包
    pub vip_type: i64,
    pub music_u: String,
    pub message: String,
}

fn hex_lower(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

/// eapi 参数加密
fn eapi_params(url: &str, payload: &Value) -> Result<String, String> {
    let text = serde_json::to_string(payload).map_err(|e| e.to_string())?;
    let mut h = Md5::new();
    h.update(format!("nobody{}use{}md5forencrypt", url, text).as_bytes());
    let digest = hex_lower(&h.finalize());
    let data = format!("{}-36cd479b6b5-{}-36cd479b6b5-{}", url, text, digest);

    let mut bytes = data.into_bytes();
    let pad = 16 - bytes.len() % 16;
    bytes.extend(std::iter::repeat(pad as u8).take(pad));

    let cipher = Aes128::new(aes::cipher::generic_array::GenericArray::from_slice(EAPI_KEY));
    for chunk in bytes.chunks_mut(16) {
        let block = aes::cipher::generic_array::GenericArray::from_mut_slice(chunk);
        cipher.encrypt_block(block);
    }
    Ok(bytes.iter().map(|b| format!("{:02X}", b)).collect())
}

fn http() -> Result<reqwest::Client, String> {
    // 网易云对 HTTP/2 + rustls 指纹会判风控(-460); 强制 HTTP/1.1 并用常见客户端头
    reqwest::Client::builder()
        .no_proxy()
        .tcp_nodelay(true)
        .http1_only()
        .use_native_tls()
        .build()
        .map_err(|e| e.to_string())
}

/// 调 eapi 接口; path 形如 "/search/get"
async fn eapi(music_u: &str, path: &str, payload: Value) -> Result<Value, String> {
    let url = format!("/api{}", path);
    let payload = payload;
    let params = eapi_params(&url, &payload)?;
    let c = http()?;
    let resp = c
        .post(format!("{}/eapi{}", EAPI_HOST, path))
        .header("User-Agent", UA)
        .header("Referer", "https://music.163.com/")
        .header("Origin", "https://music.163.com")
        .header("Accept", "*/*")
        .header("Accept-Language", "zh-CN,zh;q=0.9")
        .header("Connection", "keep-alive")
        .header(
            "Cookie",
            format!(
                "MUSIC_U={}; os=pc; appver=3.1.44.205670; channel=netease; osver=Microsoft-Windows-11; deviceId=youziqqmusic",
                music_u
            ),
        )
        .form(&[("params", params)])
        .send()
        .await
        .map_err(|e| format!("请求网易云失败: {}", e))?;
    let status = resp.status();
    let txt = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("网易云 HTTP {}: {}", status, txt.chars().take(120).collect::<String>()));
    }
    serde_json::from_str(&txt).map_err(|e| {
        format!(
            "解析网易云响应失败: {} ({})",
            e,
            txt.chars().take(120).collect::<String>()
        )
    })
}

// ---------------- 内存扫描 (抓 MUSIC_U) ----------------

#[cfg(windows)]
mod mem {
    use std::ffi::c_void;

    pub const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    pub const PROCESS_VM_READ: u32 = 0x0010;
    pub const MEM_COMMIT: u32 = 0x1000;
    pub const PAGE_GUARD: u32 = 0x100;
    pub const TH32CS_SNAPPROCESS: u32 = 0x02;

    #[repr(C)]
    pub struct MBI {
        pub base: u64,
        pub alloc_base: u64,
        pub alloc_protect: u32,
        pub _a1: u32,
        pub region_size: u64,
        pub state: u32,
        pub protect: u32,
        pub ty: u32,
        pub _a2: u32,
    }

    #[repr(C)]
    pub struct PROCESSENTRY32W {
        pub dw_size: u32,
        pub cnt_usage: u32,
        pub th32_process_id: u32,
        pub th32_default_heap_id: usize,
        pub th32_module_id: u32,
        pub cnt_threads: u32,
        pub th32_parent_process_id: u32,
        pub pc_pri_class_base: i32,
        pub dw_flags: u32,
        pub sz_exe_file: [u16; 260],
    }

    pub type HANDLE = *mut c_void;

    #[link(name = "kernel32")]
    extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> HANDLE;
        pub fn CloseHandle(h: HANDLE) -> i32;
        pub fn VirtualQueryEx(h: HANDLE, addr: *const c_void, mbi: *mut MBI, len: usize) -> usize;
        pub fn ReadProcessMemory(
            h: HANDLE,
            addr: *const c_void,
            buf: *mut c_void,
            size: usize,
            read: *mut usize,
        ) -> i32;
        pub fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> HANDLE;
        pub fn Process32FirstW(h: HANDLE, e: *mut PROCESSENTRY32W) -> i32;
        pub fn Process32NextW(h: HANDLE, e: *mut PROCESSENTRY32W) -> i32;
    }

    fn readable(p: u32) -> bool {
        matches!(p, 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80 | 0x4000_0000)
    }

    /// 找出所有 cloudmusic.exe 的 pid
    pub fn find_pids() -> Vec<u32> {
        let mut out = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() {
                return out;
            }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dw_size = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e);
            while ok == 1 {
                let name = String::from_utf16_lossy(&e.sz_exe_file)
                    .trim_end_matches('\0')
                    .to_string();
                if name.eq_ignore_ascii_case("cloudmusic.exe") {
                    out.push(e.th32_process_id);
                }
                ok = Process32NextW(snap, &mut e);
            }
            CloseHandle(snap);
        }
        out
    }

    /// 扫一个进程所有可读内存, 找形如 `MUSIC_U=xxx` 的串
    pub fn scan_music_u(pid: u32, out: &mut Vec<String>) {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
            if h.is_null() {
                return;
            }
            let mut addr: u64 = 0;
            let mut mbi: MBI = std::mem::zeroed();
            let mut buf = vec![0u8; 1 << 20];
            loop {
                if VirtualQueryEx(h, addr as *const c_void, &mut mbi, std::mem::size_of::<MBI>()) == 0
                {
                    break;
                }
                let (base, size) = (mbi.base, mbi.region_size);
                if size == 0 {
                    break;
                }
                if mbi.state == MEM_COMMIT && readable(mbi.protect) && (mbi.protect & PAGE_GUARD) == 0
                {
                    let mut off: u64 = 0;
                    while off < size {
                        let c = std::cmp::min(1usize << 20, (size - off) as usize);
                        let mut read: usize = 0;
                        if ReadProcessMemory(
                            h,
                            (base + off) as *const c_void,
                            buf.as_mut_ptr() as *mut c_void,
                            c,
                            &mut read,
                        ) != 0
                        {
                            let txt = String::from_utf8_lossy(&buf[..read]);
                            collect(&txt, out);
                        }
                        off += c as u64;
                    }
                }
                addr = base + size;
            }
            CloseHandle(h);
        }
    }

    fn collect(s: &str, out: &mut Vec<String>) {
        let mut idx = 0;
        while let Some(p) = s[idx..].find("MUSIC_U=") {
            let start = idx + p + 8;
            let rest = &s[start..];
            let end = rest
                .find(|c: char| c == ';' || c.is_whitespace() || c == '"' || c == '&' || c == '\'')
                .unwrap_or(rest.len());
            let v = &rest[..end];
            // 实测有效串 ~994 字符; 太短的都是游客态
            if v.len() >= 200 && v.chars().all(|c| c.is_ascii_graphic()) {
                out.push(v.to_string());
            }
            idx = start + end;
            if idx >= s.len() {
                break;
            }
        }
    }
}

/// 抓取并验证网易云登录态
pub async fn grab_login() -> NeLogin {
    #[cfg(not(windows))]
    {
        return NeLogin {
            found: false,
            nickname: String::new(),
            user_id: 0,
            vip_type: 0,
            music_u: String::new(),
            message: "仅支持 Windows".to_string(),
        };
    }

    #[cfg(windows)]
    {
        let pids = mem::find_pids();
        if pids.is_empty() {
            return NeLogin {
                found: false,
                nickname: String::new(),
                user_id: 0,
                vip_type: 0,
                music_u: String::new(),
                message: "未检测到网易云音乐进程（请先打开客户端并登录）".to_string(),
            };
        }

        let mut cands: Vec<String> = Vec::new();
        for pid in pids {
            mem::scan_music_u(pid, &mut cands);
        }
        // 长的优先（有效的是 ~994 字符, 短的为游客态）
        cands.sort_by_key(|s| std::cmp::Reverse(s.len()));
        cands.dedup();

        for u in cands.iter().take(10) {
            if let Ok(v) = eapi(u, "/nuser/account/get", json!({})).await {
                let profile = &v["profile"];
                let nickname = profile["nickname"].as_str().unwrap_or("");
                if !nickname.is_empty() {
                    return NeLogin {
                        found: true,
                        nickname: nickname.to_string(),
                        user_id: profile["userId"].as_i64().unwrap_or(0),
                        vip_type: profile["vipType"].as_i64().unwrap_or(0),
                        music_u: u.clone(),
                        message: String::new(),
                    };
                }
            }
        }

        NeLogin {
            found: false,
            nickname: String::new(),
            user_id: 0,
            vip_type: 0,
            music_u: String::new(),
            message: format!(
                "找到 {} 个 MUSIC_U 候选但都无法登录（在网易云客户端里重新登录一次再试）",
                cands.len()
            ),
        }
    }
}

// ---------------- 搜索 ----------------

fn to_song(v: &Value) -> Song {
    let id = v["id"].as_i64().unwrap_or(0);
    let ar = v["ar"].as_array().or_else(|| v["artists"].as_array());
    let singer = ar
        .map(|a| {
            a.iter()
                .map(|x| Singer {
                    mid: x["id"].as_i64().map(|i| i.to_string()).unwrap_or_default(),
                    name: x["name"].as_str().unwrap_or("").to_string(),
                })
                .collect()
        })
        .unwrap_or_default();

    let al = &v["al"];
    let al = if al.is_null() { &v["album"] } else { al };
    let cover = al["picUrl"].as_str().unwrap_or("").to_string();

    Song {
        mid: if id > 0 { id.to_string() } else { String::new() },
        name: v["name"].as_str().unwrap_or("").to_string(),
        subtitle: v["alia"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        interval: v["dt"]
            .as_i64()
            .or_else(|| v["duration"].as_i64())
            .unwrap_or(0)
            / 1000,
        singer,
        album: Album {
            mid: al["id"].as_i64().map(|i| i.to_string()).unwrap_or_default(),
            name: al["name"].as_str().unwrap_or("").to_string(),
            pmid: String::new(),
        },
        file: SongFile {
            media_mid: String::new(),
            size_flac: 0,
            size_320mp3: 0,
            size_192ogg: 0,
            size_128mp3: 0,
        },
        source: "netease".to_string(),
        cover_url: cover,
    }
}

/// 搜索歌曲
pub async fn search(music_u: &str, keyword: &str, limit: i64, offset: i64) -> Result<Vec<Song>, String> {
    let v = eapi(
        music_u,
        "/search/get",
        json!({ "s": keyword, "type": 1, "limit": limit, "offset": offset, "total": true }),
    )
    .await?;
    let songs = v["result"]["songs"].as_array();
    Ok(songs
        .map(|a| a.iter().map(to_song).collect())
        .unwrap_or_default())
}

/// 补齐搜索结果的封面/精确时长
/// eapi `/search/get` 返回旧结构且没有 picUrl, 必须用 `/v3/song/detail` 补
async fn fill_details(music_u: &str, songs: &mut [Song]) {
    let ids: Vec<Value> = songs
        .iter()
        .filter_map(|s| s.mid.parse::<i64>().ok())
        .map(|i| json!({ "id": i }))
        .collect();
    if ids.is_empty() {
        return;
    }
    let c = match serde_json::to_string(&ids) {
        Ok(v) => v,
        Err(_) => return,
    };
    let Ok(v) = eapi(music_u, "/v3/song/detail", json!({ "c": c })).await else {
        return;
    };
    let Some(arr) = v["songs"].as_array() else { return };

    let mut pic: std::collections::HashMap<String, (String, i64)> = std::collections::HashMap::new();
    for x in arr {
        let id = x["id"].as_i64().unwrap_or(0).to_string();
        let u = x["al"]["picUrl"]
            .as_str()
            .or_else(|| x["album"]["picUrl"].as_str())
            .unwrap_or("")
            .to_string();
        let dt = x["dt"]
            .as_i64()
            .or_else(|| x["duration"].as_i64())
            .unwrap_or(0);
        pic.insert(id, (u, dt));
    }
    for s in songs.iter_mut() {
        if let Some((u, dt)) = pic.get(&s.mid) {
            if s.cover_url.is_empty() {
                s.cover_url = u.clone();
            }
            if dt > &0 {
                s.interval = dt / 1000;
            }
        }
    }
}

/// 搜索返回的总数
pub async fn search_with_total(
    music_u: &str,
    keyword: &str,
    limit: i64,
    offset: i64,
) -> Result<(Vec<Song>, i64), String> {
    let v = eapi(
        music_u,
        "/search/get",
        json!({ "s": keyword, "type": 1, "limit": limit, "offset": offset, "total": true }),
    )
    .await?;
    let total = v["result"]["songCount"].as_i64().unwrap_or(0);
    let mut songs: Vec<Song> = v["result"]["songs"]
        .as_array()
        .map(|a| a.iter().map(to_song).collect())
        .unwrap_or_default();
    fill_details(music_u, &mut songs).await;
    Ok((songs, total))
}

// ---------------- 下载 ----------------

fn level_of(code: i32) -> &'static str {
    match code {
        0 => "standard",
        1 => "exhigh",
        2 => "lossless",
        3 => "hires",
        4 => "jyeffect",
        _ => "exhigh",
    }
}

fn level_label(code: i32) -> &'static str {
    match code {
        0 => "标准 128k",
        1 => "极高 320k",
        2 => "无损",
        3 => "高解析度无损",
        4 => "高清臻音",
        _ => "极高 320k",
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct NeUrl {
    pub url: String,
    pub size: i64,
    pub br: i64,
    pub kind: String,
}

/// 取某档音质的下载直链 (失败自动往下降级)
pub async fn song_url(music_u: &str, id: i64, quality: i32) -> Result<(NeUrl, i32), String> {
    let order: Vec<i32> = match quality {
        0 => vec![0, 1, 2],
        1 => vec![1, 2, 0],
        2 => vec![2, 1, 0],
        3 => vec![3, 2, 1],
        4 => vec![4, 3, 2],
        _ => vec![1, 2, 0],
    };
    let mut last = String::from("无可用音质");
    for q in order {
        let lv = level_of(q);
        // 注意: /song/enhance/player/url/v1 对脚本请求返回 -460 风控,
        // 下载场景应使用 download/url/v1 (同样校验会员, 但不受播放风控影响)
        let v = eapi(
            music_u,
            "/song/enhance/download/url/v1",
            json!({ "id": id, "level": lv }),
        )
        .await?;
        let d = &v["data"];
        let url = d["url"].as_str().unwrap_or("");
        if !url.is_empty() {
            return Ok((
                NeUrl {
                    url: url.to_string(),
                    size: d["size"].as_i64().unwrap_or(0),
                    br: d["br"].as_i64().unwrap_or(0),
                    kind: d["type"].as_str().unwrap_or("mp3").to_string(),
                },
                q,
            ));
        }
        last = format!("{} 无直链 (code={})", level_label(q), d["code"].as_i64().unwrap_or(-1));
    }
    Err(format!("获取网易云下载链接失败: {}", last))
}

/// 取歌词 (LRC)
pub async fn lyric(music_u: &str, id: i64) -> Result<String, String> {
    let v = eapi(
        music_u,
        "/song/lyric",
        json!({ "id": id, "lv": -1, "tv": -1, "csrf_token": "" }),
    )
    .await?;
    Ok(v["lrc"]["lyric"].as_str().unwrap_or("").to_string())
}

/// 下载并保存（明文 mp3/flac，无需解密）
#[allow(clippy::too_many_arguments)]
pub async fn download(
    music_u: &str,
    id: i64,
    song_name: &str,
    singer: &str,
    cover_url: &str,
    quality: i32,
    output_dir: &str,
    save_cover: bool,
    on_progress: crate::download::ProgressFn,
) -> Result<crate::download::UnlockResult, String> {
    let (info, used_q) = song_url(music_u, id, quality).await?;

    // 下载（网易云不加密，直接并发拉）
    let client = http()?;
    let t0 = std::time::Instant::now();
    let bytes = crate::download::download_bytes(&client, &info.url, UA, on_progress).await?;
    eprintln!(
        "[ne] 下载 {} 字节, {:.2}s ({} {})",
        bytes.len(),
        t0.elapsed().as_secs_f64(),
        level_label(used_q),
        info.kind
    );

    // 目录
    let base = if output_dir.trim().is_empty() {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\".to_string());
        std::path::PathBuf::from(home).join("Music")
    } else {
        std::path::PathBuf::from(output_dir.trim())
    };
    let music_dir = base.join("music");
    let cover_dir = base.join("covers");
    let lyric_dir = base.join("lyrics");
    for d in [&music_dir, &cover_dir, &lyric_dir] {
        std::fs::create_dir_all(d).map_err(|e| format!("创建目录失败: {}", e))?;
    }

    let safe = crate::download::sanitize_filename(&format!("{} - {}", singer, song_name));
    let ext = if info.kind.is_empty() { "mp3" } else { &info.kind };
    let out_path = music_dir.join(format!("{}.{}", safe, ext));
    std::fs::write(&out_path, &bytes).map_err(|e| format!("写入失败: {}", e))?;

    // 封面
    let mut cover_path = String::new();
    if save_cover && !cover_url.is_empty() {
        if let Ok(r) = client
            .get(cover_url)
            .header("User-Agent", UA)
            .send()
            .await
        {
            if r.status().is_success() {
                if let Ok(b) = r.bytes().await {
                    if b.len() > 1024 {
                        let p = cover_dir.join(format!("{}.jpg", safe));
                        if std::fs::write(&p, &b).is_ok() {
                            cover_path = p.to_string_lossy().to_string();
                        }
                    }
                }
            }
        }
    }

    // 歌词
    let mut lyric_path = String::new();
    if let Ok(lrc) = lyric(music_u, id).await {
        if !lrc.trim().is_empty() {
            let p = lyric_dir.join(format!("{}.lrc", safe));
            if std::fs::write(&p, lrc.as_bytes()).is_ok() {
                lyric_path = p.to_string_lossy().to_string();
            }
        }
    }

    let downgraded = used_q != quality;
    let mut msg = if downgraded {
        format!(
            "所选音质不可用，已降级为 {} · {}",
            level_label(used_q),
            fmt_mb(bytes.len())
        )
    } else {
        format!("已保存 {} · {}", level_label(used_q), fmt_mb(bytes.len()))
    };
    if !cover_path.is_empty() {
        msg.push_str(" · 封面");
    }
    if !lyric_path.is_empty() {
        msg.push_str(" · 歌词");
    }

    Ok(crate::download::UnlockResult {
        success: true,
        output_path: out_path.to_string_lossy().to_string(),
        format: ext.to_string(),
        quality: level_label(used_q).to_string(),
        downgraded,
        size: std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0),
        cover_path,
        lyric_path,
        message: msg,
    })
}

fn fmt_mb(n: usize) -> String {
    if n >= 1048576 {
        format!("{:.1} MB", n as f64 / 1048576.0)
    } else {
        format!("{:.0} KB", n as f64 / 1024.0)
    }
}

// 供并发下载统计用
pub type ProgressFn = Arc<dyn Fn(u64, u64) + Send + Sync>;
#[allow(dead_code)]
pub fn no_progress() -> ProgressFn {
    Arc::new(|_, _| {})
}

#[allow(dead_code)]
fn unused_atomic() {
    let _ = AtomicU64::new(0).fetch_add(1, Ordering::Relaxed);
}

// ---------------- 歌单 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct NePlaylist {
    pub id: String,
    pub name: String,
    pub cover: String,
    pub song_count: i64,
    /// created(我创建) | fav(我收藏)
    pub kind: String,
}

/// 我的歌单 (含创建与收藏)
pub async fn user_playlists(music_u: &str, uid: i64) -> Result<Vec<NePlaylist>, String> {
    let v = eapi(
        music_u,
        "/user/playlist",
        json!({ "uid": uid, "limit": 1000, "offset": 0, "includeVideo": true }),
    )
    .await?;
    let Some(arr) = v["playlist"].as_array() else {
        return Err("网易云歌单列表为空".to_string());
    };
    let mut out = Vec::new();
    for p in arr {
        let id = p["id"].as_i64().unwrap_or(0);
        if id <= 0 {
            continue;
        }
        let creator = p["creator"]["userId"].as_i64().unwrap_or(0);
        out.push(NePlaylist {
            id: id.to_string(),
            name: p["name"].as_str().unwrap_or("未命名歌单").to_string(),
            cover: p["coverImgUrl"].as_str().unwrap_or("").to_string(),
            song_count: p["trackCount"].as_i64().unwrap_or(0),
            kind: if creator == uid {
                "created".to_string()
            } else {
                "fav".to_string()
            },
        });
    }
    Ok(out)
}

/// 歌单详情: (歌单名, 封面, 歌曲)
pub async fn playlist_songs(
    music_u: &str,
    id: &str,
) -> Result<(String, String, Vec<Song>), String> {
    let v = eapi(
        music_u,
        "/v6/playlist/detail",
        json!({ "id": id.parse::<i64>().unwrap_or(0), "n": 1000, "s": 0 }),
    )
    .await?;
    let pl = &v["playlist"];
    let name = pl["name"].as_str().unwrap_or("网易云歌单").to_string();
    let cover = pl["coverImgUrl"].as_str().unwrap_or("").to_string();
    let songs = pl["tracks"]
        .as_array()
        .map(|a| a.iter().map(to_song).collect::<Vec<_>>())
        .unwrap_or_default();
    Ok((name, cover, songs))
}

/// 导入网易云歌单: 建歌单 + 下封面 + 写未下载占位
#[tauri::command(rename = "import_netease_playlist")]
pub async fn import_netease_playlist_cmd(
    app: tauri::AppHandle,
    playlist_id: String,
    cover_url: String,
    music_u: String,
    output_dir: String,
    quality: i32,
) -> Result<crate::qqlist::ImportResult, String> {
    let (name, real_cover, songs) = playlist_songs(&music_u, &playlist_id).await?;
    if songs.is_empty() {
        return Err("这个歌单里没有歌曲".to_string());
    }

    let pid = crate::playlist::create_with_source(&app, &name, "netease")?;

    let base = if output_dir.trim().is_empty() {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C://".to_string());
        std::path::PathBuf::from(home).join("Music")
    } else {
        std::path::PathBuf::from(output_dir.trim())
    };
    let cover_dir = base.join("covers");
    std::fs::create_dir_all(&cover_dir).map_err(|e| format!("创建封面目录失败: {}", e))?;

    let client = http()?;
    let mut covers = 0i64;

    // 歌单封面
    let mut playlist_cover = String::new();
    let pl_url = if cover_url.trim().is_empty() {
        real_cover
    } else {
        cover_url.clone()
    };
    if !pl_url.is_empty() {
        if let Some(p) =
            crate::qqlist::fetch_cover(&client, &pl_url, &cover_dir, &format!("_playlist_{}", pid))
                .await
        {
            playlist_cover = p;
            covers += 1;
        }
    }
    if !playlist_cover.is_empty() {
        let _ = crate::playlist::set_cover(&app, pid, Some(&playlist_cover));
    }

    // 按音质档位取格式/预估大小
    let (fmt, br) = match quality {
        0 | 1 => ("mp3", if quality == 0 { 128000 } else { 320000 }),
        2 => ("flac", 955304),
        3 => ("flac", 1724414),
        _ => ("flac", 2938050),
    };

    for s in &songs {
        let singer = s
            .singer
            .iter()
            .map(|x| x.name.clone())
            .collect::<Vec<_>>()
            .join("、");
        let stem = crate::download::sanitize_filename(&format!("{} - {}", singer, s.name));
        let cover = if s.cover_url.is_empty() {
            None
        } else {
            crate::qqlist::fetch_cover(&client, &s.cover_url, &cover_dir, &stem).await
        };
        if cover.is_some() {
            covers += 1;
        }

        // 本地已有同曲 -> 直接标记已下载
        let hit = crate::library::find_by_key(
            &app,
            &crate::library::song_key(&singer, &s.name),
        );
        if let Some((lp, lsz, lf)) = &hit {
            crate::library::set_local_source(&app, lp, "netease");
            let _ = crate::playlist::mark_track_downloaded(
                &app, pid, &s.mid, lp, None, None, lf, *lsz,
            );
        }

        let size = (br * s.interval) / 8;
        let _ = crate::playlist::insert_pending_track(
            &app,
            pid,
            &s.mid,
            "",
            &s.album.mid,
            &s.name,
            &singer,
            cover.as_deref(),
            fmt,
            size,
            "netease",
        );
    }

    Ok(crate::qqlist::ImportResult {
        playlist_id: pid,
        name,
        total: songs.len() as i64,
        covers_saved: covers,
        cover_path: playlist_cover,
    })
}

// ---------------- Tauri 命令 ----------------

#[tauri::command(rename = "list_netease_playlists")]
pub async fn list_netease_playlists_cmd(
    music_u: String,
    uid: i64,
) -> Result<Vec<NePlaylist>, String> {
    user_playlists(&music_u, uid).await
}

#[tauri::command(rename = "grab_netease_login")]
pub async fn grab_netease_login_cmd() -> NeLogin {
    grab_login().await
}

#[derive(serde::Serialize)]
pub struct NeSearchResult {
    pub songs: Vec<Song>,
    pub total: i64,
}

#[tauri::command(rename = "search_netease")]
pub async fn search_netease_cmd(
    music_u: String,
    keyword: String,
    limit: i64,
    offset: i64,
) -> Result<NeSearchResult, String> {
    let (songs, total) = search_with_total(&music_u, &keyword, limit, offset).await?;
    Ok(NeSearchResult { songs, total })
}

#[tauri::command(rename = "download_netease")]
pub async fn download_netease_cmd(
    app: tauri::AppHandle,
    task_id: String,
    id: String,
    song_name: String,
    singer: String,
    cover_url: String,
    quality: i32,
    output_dir: String,
    save_cover: bool,
    music_u: String,
) -> Result<crate::download::UnlockResult, String> {
    use tauri::Emitter;

    let last = Arc::new(AtomicU64::new(0));
    let app2 = app.clone();
    let id2 = task_id.clone();
    let progress: crate::download::ProgressFn = Arc::new(move |done: u64, total: u64| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        if now.saturating_sub(last.load(Ordering::Relaxed)) < 120 && done != total {
            return;
        }
        last.store(now, Ordering::Relaxed);
        let _ = app2.emit(
            "download-progress",
            serde_json::json!({ "id": id2, "downloaded": done, "total": total }),
        );
    });

    // 已下载检测 (同一首歌不同音质也识别)
    let key = crate::library::song_key(&singer, &song_name);
    let target_fmt = if quality >= 2 { 4 } else { 1 };
    if let Some((p, sz, f)) = crate::library::find_by_key(&app, &key) {
        let (fr, _) = crate::library::quality_rank(&f, sz);
        if fr >= target_fmt {
            return Ok(crate::download::UnlockResult {
                success: true,
                output_path: p,
                format: f.clone(),
                quality: "已有".to_string(),
                downgraded: false,
                size: sz.max(0) as u64,
                cover_path: String::new(),
                lyric_path: String::new(),
                message: format!("这首歌已下载过（{}），直接从本地播放", f.to_uppercase()),
            });
        }
    }

    let sid = id.parse::<i64>().unwrap_or(0);
    let r = download(
        &music_u,
        sid,
        &song_name,
        &singer,
        &cover_url,
        quality,
        &output_dir,
        save_cover,
        progress,
    )
    .await?;
    if r.success {
        crate::library::set_local_source(&app, &r.output_path, "netease");
        let removed = crate::library::dedupe_keep(&app, &key, &r.output_path);
        if !removed.is_empty() {
            eprintln!("[dedupe] 已清理同曲低音质文件 {} 个", removed.len());
        }
    }
    Ok(r)
}


#[cfg(test)]
mod tests {
    use super::*;

    /// 真实验证: 抓登录态 -> 搜索「错位时空」-> 各音质直链
    /// cargo test --lib test_real_netease -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn test_real_netease() {
        let l = grab_login().await;
        println!("found={} nickname={:?} uid={} vip={}", l.found, l.nickname, l.user_id, l.vip_type);
        if !l.found {
            println!("未登录: {}", l.message);
            return;
        }
        assert!(l.vip_type > 0, "应为 VIP 账号");

        let (songs, total) = search_with_total(&l.music_u, "错位时空", 5, 0)
            .await
            .expect("搜索失败");
        println!("搜索到 {} 条(总 {}):", songs.len(), total);
        for s in &songs {
            println!(
                "  - {:<26} {} | id={} cover={}",
                s.name,
                s.singer.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join("/"),
                s.mid,
                if s.cover_url.is_empty() { "无" } else { "有" }
            );
        }
        assert!(!songs.is_empty(), "应搜到歌");
        assert!(songs.iter().all(|s| s.source == "netease"));
        assert!(songs.iter().all(|s| !s.mid.is_empty() && !s.cover_url.is_empty()));

        let id = songs[0].mid.parse::<i64>().unwrap();

        for q in [0, 1, 2, 3, 4] {
            match song_url(&l.music_u, id, q).await {
                Ok((u, used)) => println!(
                    "  音质 {} -> {} br={} size={} url={}...",
                    level_label(q),
                    level_label(used),
                    u.br,
                    u.size,
                    &u.url[..u.url.len().min(48)]
                ),
                Err(e) => println!("  音质 {} ERR {}", level_label(q), e),
            }
        }

        // 歌单
        let pls = user_playlists(&l.music_u, l.user_id).await.expect("拉歌单失败");
        println!("\n歌单 {} 个:", pls.len());
        for p in &pls {
            println!("  [{}] {:<18} {:>4} 首 id={}", p.kind, p.name, p.song_count, p.id);
        }
        assert!(!pls.is_empty());
        let target = pls.iter().find(|p| p.name.contains("柚子")).expect("没找到柚子歌单");
        let (pname, pcover, songs2) = playlist_songs(&l.music_u, &target.id).await.expect("拉详情失败");
        println!(
            "「{}」{} 首 cover={}",
            pname,
            songs2.len(),
            if pcover.is_empty() { "无" } else { "有" }
        );
        for s2 in songs2.iter().take(4) {
            println!(
                "  - {:<24} {} | id={} cover={}",
                s2.name,
                s2.singer.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join("/"),
                s2.mid,
                if s2.cover_url.is_empty() { "无" } else { "有" }
            );
        }
        assert!(!songs2.is_empty(), "柚子歌单应有歌");
        assert!(songs2.iter().all(|s| !s.mid.is_empty() && !s.cover_url.is_empty()));

        // 下载 (极高 320k)
        let dir = std::env::temp_dir().join("youzi_ne_dl");
        let _ = std::fs::remove_dir_all(&dir);
        let dl = download(
            &l.music_u,
            id,
            "错位时空",
            "艾辰",
            &songs[0].cover_url,
            1,
            &dir.to_string_lossy(),
            true,
            crate::download::no_progress(),
        )
        .await
        .expect("下载失败");
        println!("下载: {}", dl.message);
        println!("  输出: {}", dl.output_path);
        println!("  封面: {}", dl.cover_path);
        println!("  歌词: {}", dl.lyric_path);
        let meta = std::fs::metadata(&dl.output_path).expect("文件不存在");
        println!("  大小: {} 字节", meta.len());
        assert_eq!(dl.format, "mp3", "极高应为 mp3");
        assert!(meta.len() > 1_000_000, "文件过小");
        assert!(!dl.cover_path.is_empty(), "应保存封面");
        assert!(!dl.lyric_path.is_empty(), "应保存歌词");
        let _ = std::fs::remove_dir_all(&dir);

        // 歌词
        let lrc = lyric(&l.music_u, id).await.unwrap_or_default();
        println!("歌词 {} 字符, 含时间轴={}", lrc.len(), lrc.contains("[00:"));
        assert!(lrc.contains("[00:"), "歌词应有时间轴");
    }
}
