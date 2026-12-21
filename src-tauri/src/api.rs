//! QQ 音乐接口 (逆向自 musicu.fcg)
//!
//! 搜索: music.search.SearchCgiService / DoSearchForQQMusicDesktop
//! 下载链接: music.vkey.GetEDownUrl / CgiGetEDownUrl
//! ekey: music.vkey.GetEVkey / CgiGetEVkey
//!
//! 关键: 搜索接口必须带登录态 comm.authst + uin, 否则被风控过滤 (is_filter=-12)

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const API: &str = "https://u.y.qq.com/cgi-bin/musicu.fcg";

// ---------------- 数据模型 ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Singer {
    pub mid: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Album {
    pub mid: String,
    pub name: String,
    pub pmid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongFile {
    pub media_mid: String,
    pub size_flac: i64,
    pub size_320mp3: i64,
    pub size_192ogg: i64,
    pub size_128mp3: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Song {
    pub mid: String,
    pub name: String,
    pub subtitle: String,
    pub interval: i64,
    pub singer: Vec<Singer>,
    pub album: Album,
    pub file: SongFile,
    /// 来源: qq | netease
    #[serde(default)]
    pub source: String,
    /// 直链封面 URL (网易云用它, QQ 用 albummid 拼)
    #[serde(default)]
    pub cover_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub sum: i64,
    pub nextpage: i64,
    pub curpage: i64,
    pub songs: Vec<Song>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadInfo {
    pub purl: String,
    pub result: i64,
    pub filename: String,
    pub songmid: String,
    /// GetEDownUrl 直接下发的 ekey (非空则无需再调 GetEVkey)
    pub ekey: String,
}

// ---------------- 请求封装 ----------------

pub(crate) async fn musicu_post(body: &Value) -> Result<Value, String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .post(API)
        .header("Content-Type", "application/json")
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
        )
        .header("Referer", "https://y.qq.com/")
        .json(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let text = resp.text().await.map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("JSON 解析失败: {} / {}", e, &text[..200.min(text.len())]))
}

pub(crate) fn parse_song(v: &Value) -> Song {
    let singer = v
        .get("singer")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .map(|s| Singer {
                    mid: s.get("mid").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    name: s.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                })
                .collect()
        })
        .unwrap_or_default();

    let album = v
        .get("album")
        .map(|a| Album {
            mid: a.get("mid").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            name: a.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            pmid: a.get("pmid").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        })
        .unwrap_or(Album {
            mid: String::new(),
            name: String::new(),
            pmid: String::new(),
        });

    let file = v
        .get("file")
        .map(|f| SongFile {
            media_mid: f.get("media_mid").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            size_flac: f.get("size_flac").and_then(|x| x.as_i64()).unwrap_or(0),
            size_320mp3: f.get("size_320mp3").and_then(|x| x.as_i64()).unwrap_or(0),
            size_192ogg: f.get("size_192ogg").and_then(|x| x.as_i64()).unwrap_or(0),
            size_128mp3: f.get("size_128mp3").and_then(|x| x.as_i64()).unwrap_or(0),
        })
        .unwrap_or(SongFile {
            media_mid: String::new(),
            size_flac: 0,
            size_320mp3: 0,
            size_192ogg: 0,
            size_128mp3: 0,
        });

    Song {
        mid: v.get("mid").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        name: v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        subtitle: v
            .get("subtitle")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        interval: v.get("interval").and_then(|x| x.as_i64()).unwrap_or(0),
        singer,
        album,
        file,
        source: "qq".to_string(),
        cover_url: String::new(),
    }
}

/// 搜索歌曲
/// search_type: 0=单曲 1=歌手 2=专辑 3=歌单 7=歌词 8=用户
pub async fn search(
    query: &str,
    search_type: i32,
    page_num: i32,
    num_per_page: i32,
    authst: &str,
    uin: &str,
) -> Result<SearchResult, String> {
    let body = json!({
        "comm": {
            "authst": authst,
            "ct": "19",
            "cv": "1859",
            "uin": uin,
            "tmeLoginType": "3",
        },
        "req_1": {
            "method": "DoSearchForQQMusicDesktop",
            "module": "music.search.SearchCgiService",
            "param": {
                "num_per_page": num_per_page,
                "page_num": page_num,
                "query": query,
                "search_type": search_type,
                "remoteplace": "txt.yqq.center",
            },
        },
    });

    let resp = musicu_post(&body).await?;
    let data = &resp["req_1"]["data"];
    let meta = &data["meta"];
    let songs = data["body"]["song"]["list"]
        .as_array()
        .map(|arr| arr.iter().map(parse_song).collect())
        .unwrap_or_default();

    Ok(SearchResult {
        sum: meta.get("sum").and_then(|x| x.as_i64()).unwrap_or(0),
        nextpage: meta.get("nextpage").and_then(|x| x.as_i64()).unwrap_or(-1),
        curpage: meta.get("curpage").and_then(|x| x.as_i64()).unwrap_or(1),
        songs,
    })
}

/// 获取下载链接 (purl)
pub async fn get_download_url(
    filename: &str,
    songmid: &str,
    authst: &str,
    uin: &str,
) -> Result<DownloadInfo, String> {
    let body = json!({
        "comm": {
            "authst": authst,
            "ct": "19",
            "cv": "1859",
            "uin": uin,
            "tmeLoginType": "3",
        },
        "req_1": {
            "module": "music.vkey.GetEDownUrl",
            "method": "CgiGetEDownUrl",
            "param": {
                "filename": [filename],
                "guid": "10000",
                "songmid": [songmid],
                "songtype": [1],
                "uin": uin,
                "loginflag": 1,
                "platform": "27",
                "ctx": 1,
            },
        },
    });

    let resp = musicu_post(&body).await?;
    let item = &resp["req_1"]["data"]["midurlinfo"][0];
    Ok(DownloadInfo {
        purl: item.get("purl").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        result: item.get("result").and_then(|x| x.as_i64()).unwrap_or(-1),
        filename: item
            .get("filename")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        songmid: item
            .get("songmid")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        ekey: item
            .get("ekey")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

/// 获取 ekey (解密钥匙)
pub async fn get_ekey(
    filename: &str,
    songmid: &str,
    authst: &str,
    uin: &str,
) -> Result<String, String> {
    let body = json!({
        "comm": {
            "authst": authst,
            "ct": "19",
            "cv": "1859",
            "uin": uin,
            "tmeLoginType": "3",
        },
        "req_1": {
            "module": "music.vkey.GetEVkey",
            "method": "CgiGetEVkey",
            "param": {
                "filename": [filename],
                "guid": "10000",
                "songmid": [songmid],
                "songtype": [1],
                "uin": uin,
                "loginflag": 1,
                "platform": "27",
                "ctx": 1,
            },
        },
    });

    let resp = musicu_post(&body).await?;
    let item = &resp["req_1"]["data"]["midurlinfo"][0];
    let result = item.get("result").and_then(|x| x.as_i64()).unwrap_or(-1);
    if result != 0 {
        return Err(format!(
            "取 ekey 失败: result={} (账号无该资源权限?)",
            result
        ));
    }
    Ok(item.get("ekey").and_then(|x| x.as_str()).unwrap_or("").to_string())
}

/// 取歌词 (LRC 文本)
/// 接口: music.musichallSong.PlayLyricInfo / GetPlayLyricInfo
/// 返回的 lyric 字段是 base64 编码的 LRC, 需解码
pub async fn get_lyric(songmid: &str, authst: &str, uin: &str) -> Result<String, String> {
    let body = json!({
        "comm": {
            "authst": authst,
            "ct": "11",
            "cv": "1003006",
            "uin": uin,
            "tmeLoginType": "3",
            "format": "json",
        },
        "req_1": {
            "module": "music.musichallSong.PlayLyricInfo",
            "method": "GetPlayLyricInfo",
            "param": {
                "songMID": songmid,
                "songID": 0,
            },
        },
    });

    let resp = musicu_post(&body).await?;
    let b64 = resp["req_1"]["data"]
        .get("lyric")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    if b64.is_empty() {
        return Ok(String::new());
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("歌词解码失败: {}", e))?;
    Ok(String::from_utf8_lossy(&raw).to_string())
}

// ---------------- Tauri command ----------------
#[tauri::command]
pub async fn search_song(
    query: String,
    search_type: i32,
    page_num: i32,
    authst: String,
    uin: String,
) -> Result<SearchResult, String> {
    search(&query, search_type, page_num, 30, &authst, &uin).await
}
