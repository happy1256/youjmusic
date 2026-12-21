//! 下载 + 解密 + 转码流水线
//!
//! 链路: 搜索 -> GetEDownUrl 拿 purl -> 下载密文 -> GetEVkey 拿 ekey -> QMC2 解密
//! 音质档位对应文件名前缀:
//!   F0M0 = flac (无损)  O8M0 = 320k ogg  O6M0 = 192k ogg  M8M0 = 320k mp3  M5M0 = 128k mp3

use crate::api::{get_download_url, get_ekey, get_lyric};
use crate::footer::parse;
use crate::qmc2::{make_cipher, parse_ekey};
use futures_util::StreamExt;
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// 进度回调: (已下载字节, 总字节)
pub type ProgressFn = Arc<dyn Fn(u64, u64) + Send + Sync>;

/// 空进度回调 (测试用)
pub fn no_progress() -> ProgressFn {
    Arc::new(|_, _| {})
}

#[derive(Debug, Clone, Serialize)]
pub struct UnlockResult {
    pub success: bool,
    pub output_path: String,
    pub format: String,
    /// 实际使用的音质档位名 (如「无损 FLAC」)
    pub quality: String,
    /// 是否因为所选音质不可用而自动降级
    pub downgraded: bool,
    /// 落盘文件大小 (字节), 供歌单回填 file_size
    pub size: u64,
    /// 封面 jpg 的落盘路径 (未保存则为空串)
    pub cover_path: String,
    /// 歌词 lrc 的落盘路径 (无歌词则为空串)
    pub lyric_path: String,
    pub message: String,
}

/// 音质枚举 -> CDN 文件名前缀
///
/// 实测 (2026-12):
///   F0M0 -> .mflac 无损   O8M0 -> .mgg 320k OGG   O6M0 -> .mgg 192k OGG
///   M800 -> .mp3   320k MP3 (明文, 无需 ekey)
///   M500 -> .mp3   128k MP3 (明文, 无需 ekey, 部分歌曲只有这一档)
/// 注意旧代码把 MP3 档写成 M8M0/M5M0 是错的 (会返回 104003), 正确前缀是 M800/M500。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Quality {
    Flac,    // F0M0 -> .mflac  (SQ 无损)
    Ogg320,  // O8M0 -> .mgg    (HQ 320k OGG)
    Mp3_320, // M800 -> .mp3    (HQ 320k MP3 明文)
    Ogg192,  // O6M0 -> .mgg    (标准 192k OGG)
    Mp3_128, // M500 -> .mp3    (标准 128k MP3 明文)
}

impl Quality {
    pub fn prefix(&self) -> &'static str {
        match self {
            Quality::Flac => "F0M0",
            Quality::Ogg320 => "O8M0",
            Quality::Mp3_320 => "M800",
            Quality::Ogg192 => "O6M0",
            Quality::Mp3_128 => "M500",
        }
    }
    pub fn ext(&self) -> &'static str {
        match self {
            Quality::Flac => "flac",
            Quality::Ogg320 | Quality::Ogg192 => "ogg",
            Quality::Mp3_320 | Quality::Mp3_128 => "mp3",
        }
    }
    /// CDN 上的真实后缀: VIP 加密容器是 mflac/mgg, MP3 档是明文 mp3
    pub fn cdn_ext(&self) -> &'static str {
        match self {
            Quality::Flac => "mflac",
            Quality::Ogg320 | Quality::Ogg192 => "mgg",
            Quality::Mp3_320 | Quality::Mp3_128 => "mp3",
        }
    }
    /// 是否需要 QMC2 解密 (MP3 档为明文直接落盘)
    pub fn is_encrypted(&self) -> bool {
        matches!(self, Quality::Flac | Quality::Ogg320 | Quality::Ogg192)
    }
    /// 展示名沿用 QQ 音乐官方档位叫法
    pub fn label(&self) -> &'static str {
        match self {
            Quality::Flac => "SQ 无损品质",
            Quality::Ogg320 => "HQ 高品质 320k",
            Quality::Mp3_320 => "HQ 高品质 320k MP3",
            Quality::Ogg192 => "标准品质 192k",
            Quality::Mp3_128 => "标准品质 128k",
        }
    }

    /// 从数字档位解析 (0=无损 1=高品质 2=标准; 3/4 为旧 MP3 档位)
    pub fn from_code(code: i32) -> Self {
        match code {
            0 => Quality::Flac,
            1 => Quality::Ogg320,
            2 => Quality::Ogg192,
            3 => Quality::Mp3_320,
            4 => Quality::Mp3_128,
            _ => Quality::Flac,
        }
    }

    /// 降级链: 首选在前, 之后按音质从高到低补齐所有可用档位
    pub fn fallback_chain(self) -> Vec<Quality> {
        const ORDER: [Quality; 5] = [
            Quality::Flac,
            Quality::Ogg320,
            Quality::Mp3_320,
            Quality::Ogg192,
            Quality::Mp3_128,
        ];
        let idx = ORDER.iter().position(|&q| q == self).unwrap_or(0);
        let mut chain = vec![self];
        chain.extend(ORDER.iter().skip(idx + 1).copied());
        chain.extend(ORDER.iter().take(idx).copied());
        chain
    }
}

/// CDN 返回 404/403 (链接存在但资源缺失) 不重试, 直接降级下一档
fn is_not_found_err(e: &str) -> bool {
    e.contains("404") || e.contains("403") || e.contains("410")
}

/// 校验落盘数据确实是目标格式 (防止 CDN 返回错误页/截断数据被当成音频保存)
fn audio_magic_ok(ext: &str, data: &[u8]) -> bool {
    match ext {
        "flac" => data.starts_with(b"fLaC"),
        "ogg" => data.starts_with(b"OggS"),
        "mp3" => {
            data.starts_with(b"ID3")
                || (data.len() > 1 && data[0] == 0xff && (data[1] & 0xe0) == 0xe0)
        }
        _ => !data.is_empty(),
    }
}

/// 构造 CDN 请求文件名 (QQ 音乐规范: 音质前缀 + media_mid + 加密后缀)
fn build_filename(media_mid: &str, quality: Quality) -> String {
    format!("{}{}.{}", quality.prefix(), media_mid, quality.cdn_ext())
}

/// 清洗 Windows 文件名非法字符 (< > : " / \ | ? * 及控制字符),
/// 去掉尾部空格/点, 限制长度, 防止路径失效或意外创建子目录
pub fn sanitize_filename(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    // Windows 不允许文件名以空格或点结尾
    while s.ends_with(' ') || s.ends_with('.') {
        s.pop();
    }
    // 单段文件名过长会顶爆 260 路径限制
    if s.chars().count() > 120 {
        s = s.chars().take(120).collect();
    }
    if s.trim().is_empty() {
        s = "unknown".to_string();
    }
    s
}

/// 并发分片下载: CDN 对单连接限速约 0.2MB/s, 8 连接可到 ~1.6MB/s
/// 先 Range probe 拿总长, 再按段并发拉取拼装; 不支持 Range 时回退整包。
/// 每读一块都会通过 on_progress 上报累计字节数。

/// 读取下一个数据块, 带 25 秒空闲超时 (否则连接挂起会永久卡在 8x%)
async fn next_chunk<S>(stream: &mut S) -> Result<Option<Vec<u8>>, String>
where
    S: futures_util::Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Unpin,
{
    use futures_util::StreamExt;
    match tokio::time::timeout(std::time::Duration::from_secs(25), stream.next()).await {
        Err(_) => Err("下载卡住 (25 秒无数据), 已中断".to_string()),
        Ok(None) => Ok(None),
        Ok(Some(Ok(b))) => Ok(Some(b.to_vec())),
        Ok(Some(Err(e))) => Err(format!("读取响应失败: {}", e)),
    }
}

async fn download_concurrent(
    client: &reqwest::Client,
    url: &str,
    ua: &str,
    on_progress: ProgressFn,
) -> Result<Vec<u8>, String> {
    const N: usize = 4;

    // 1) probe: 请求 1 字节拿总长
    let probe = client
        .get(url)
        .header("Range", "bytes=0-0")
        .header("User-Agent", ua)
        .send()
        .await
        .map_err(|e| format!("下载探测失败: {}", e))?;
    let status = probe.status();
    let total = probe
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.rsplit('/').next())
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|t| *t > 0);

    let total = match (status.is_success(), total) {
        (true, Some(t)) if status == reqwest::StatusCode::PARTIAL_CONTENT => t,
        _ => {
            // 不支持 Range (或返回 200 全量): 直接整包流式下载
            let r = client
                .get(url)
                .header("User-Agent", ua)
                .send()
                .await
                .map_err(|e| format!("下载失败: {}", e))?;
            if !r.status().is_success() {
                return Err(format!("下载失败: HTTP {}", r.status()));
            }
            let mut out = Vec::new();
            let mut stream = r.bytes_stream();
            while let Some(b) = next_chunk(&mut stream).await? {
                out.extend_from_slice(&b);
                on_progress(out.len() as u64, 0);
            }
            return Ok(out);
        }
    };

    // 2) 分段并发
    let part = total.div_ceil(N);
    let counter = Arc::new(AtomicU64::new(0));
    let total_u64 = total as u64;
    let mut handles = Vec::with_capacity(N);

    for i in 0..N {
        let start = i * part;
        if start >= total {
            break;
        }
        let end = (start + part - 1).min(total - 1);
        let c = client.clone();
        let u = url.to_string();
        let ua = ua.to_string();
        let counter = counter.clone();
        let on_progress = on_progress.clone();
        handles.push(tokio::spawn(async move {
            let r = c
                .get(&u)
                .header("Range", format!("bytes={}-{}", start, end))
                .header("User-Agent", ua)
                .send()
                .await
                .map_err(|e| format!("分片 {} 请求失败: {}", start, e))?;
            if !r.status().is_success() {
                return Err(format!("分片 {} 返回 {}", start, r.status()));
            }
            let mut buf = Vec::with_capacity(end - start + 1);
            let mut stream = r.bytes_stream();
            while let Some(b) = next_chunk(&mut stream).await? {
                buf.extend_from_slice(&b);
                let done = counter.fetch_add(b.len() as u64, Ordering::Relaxed) + b.len() as u64;
                on_progress(done.min(total_u64), total_u64);
            }
            Ok::<(usize, Vec<u8>), String>((start, buf))
        }));
    }

    let mut buf = vec![0u8; total];
    for h in handles {
        let (start, chunk) = h.await.map_err(|e| format!("分片任务 panic: {}", e))??;
        let end = (start + chunk.len()).min(total);
        buf[start..end].copy_from_slice(&chunk[..end - start]);
    }
    on_progress(total_u64, total_u64);
    Ok(buf)
}

/// 只下载字节流 (网易云等明文音源用, 不解密)
pub(crate) async fn download_bytes(
    client: &reqwest::Client,
    url: &str,
    ua: &str,
    on_progress: ProgressFn,
) -> Result<Vec<u8>, String> {
    download_concurrent(client, url, ua, on_progress).await
}

/// 下载加密文件并解密, 输出可播放文件
pub async fn download_and_unlock(
    songmid: String,
    media_mid: String,
    song_name: String,
    singer_name: String,
    album_mid: String,
    save_cover: bool,
    output_dir: String,
    authst: String,
    uin: String,
    quality: i32,
    on_progress: ProgressFn,
) -> Result<UnlockResult, String> {
    let preferred = Quality::from_code(quality);

    // 2. 下载 (无代理, 并发分片)
    let client = reqwest::Client::builder()
        .no_proxy()
        .tcp_nodelay(true)
        .build()
        .map_err(|e| e.to_string())?;
    let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";

    // 1+3+4. 按降级链逐个尝试: 取链接 -> CDN 实测下载 -> 解密,
    // 任一步失败 (某档无权限 / CDN 404 / 网络抖动 / ekey 失败) 都自动降级下一档
    let mut picked: Option<(Quality, Vec<u8>)> = None;
    let mut last_err = String::new();
    for cand in preferred.fallback_chain() {
        let fname = build_filename(&media_mid, cand);
        let dl = match get_download_url(&fname, &songmid, &authst, &uin).await {
            Ok(dl) if dl.result == 0 && !dl.purl.is_empty() => dl,
            Ok(dl) => {
                last_err = format!("{} 不可用 (result={})", cand.label(), dl.result);
                continue;
            }
            Err(e) => {
                last_err = format!("{} 获取下载链接失败: {}", cand.label(), e);
                continue;
            }
        };

        let url = format!("http://dl.stream.qqmusic.qq.com/{}", dl.purl);
        let t_dl = std::time::Instant::now();
        // 同档位网络抖动/5xx 重试一次; 404/403 说明该档 CDN 没有文件, 直接降级
        let mut bytes_res: Result<Vec<u8>, String> = Err("未开始下载".to_string());
        for attempt in 0..2 {
            match download_concurrent(&client, &url, ua, on_progress.clone()).await {
                Ok(b) if !b.is_empty() => {
                    bytes_res = Ok(b);
                    break;
                }
                Ok(_) => {
                    bytes_res = Err("CDN 返回空文件".to_string());
                    break;
                }
                Err(e) => {
                    let missing = is_not_found_err(&e);
                    bytes_res = Err(e);
                    if attempt == 0 && !missing {
                        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                        continue;
                    }
                    break;
                }
            }
        }
        let bytes = match bytes_res {
            Ok(b) => b,
            Err(e) => {
                eprintln!("[dl] {} 下载失败, 尝试降级: {}", cand.label(), e);
                last_err = format!("{}: {}", cand.label(), e);
                continue;
            }
        };
        eprintln!(
            "[dl] {} 下载 {} 字节, {:.2}s ({:.1} MB/s)",
            cand.label(),
            bytes.len(),
            t_dl.elapsed().as_secs_f64(),
            bytes.len() as f64 / 1048576.0 / t_dl.elapsed().as_secs_f64().max(1e-6)
        );

        // 加密档位 (flac/ogg): 取 ekey 并解密; 失败同样继续降级
        let decrypted = if cand.is_encrypted() {
            let ekey = if !dl.ekey.is_empty() {
                dl.ekey.clone()
            } else {
                match get_ekey(&fname, &songmid, &authst, &uin).await {
                    Ok(k) => k,
                    Err(e) => {
                        last_err = format!("{} 获取 ekey 失败: {}", cand.label(), e);
                        continue;
                    }
                }
            };
            if ekey.is_empty() {
                last_err = format!("{} 获取 ekey 失败 (无权限)", cand.label());
                continue;
            }
            let t_dec = std::time::Instant::now();
            match decrypt_bytes(&bytes, &ekey) {
                Ok(d) if !d.is_empty() => {
                    eprintln!(
                        "[dl] 解密 {:.2}s -> {} 字节",
                        t_dec.elapsed().as_secs_f64(),
                        d.len()
                    );
                    d
                }
                Ok(_) => {
                    last_err = format!("{} 解密结果为空", cand.label());
                    continue;
                }
                Err(e) => {
                    last_err = format!("{} 解密失败: {}", cand.label(), e);
                    continue;
                }
            }
        } else {
            // MP3 档为明文, 直接落盘
            bytes
        };

        // 校验格式头: 防止错误页/残缺数据被当成音频落盘
        if !audio_magic_ok(cand.ext(), &decrypted) {
            last_err = format!("{} 返回的不是有效音频文件, 尝试降级", cand.label());
            eprintln!("[dl] {}", last_err);
            continue;
        }

        picked = Some((cand, decrypted));
        break;
    }

    let (q, decrypted) = picked.ok_or_else(|| {
        format!(
            "该歌曲没有可下载的音质 (无损/320k/192k/128k 均无权限): {}",
            last_err
        )
    })?;
    let downgraded = q != preferred;

    // 5. 输出目录: 按类别分 music / covers / lyrics 三个子目录
    let raw_dir = output_dir.trim().to_string();
    let dir_path = if raw_dir.is_empty() {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\".to_string());
        std::path::Path::new(&home).join("Music")
    } else {
        std::path::PathBuf::from(&raw_dir)
    };
    let music_dir = dir_path.join("music");
    let cover_dir = dir_path.join("covers");
    let lyric_dir = dir_path.join("lyrics");
    for d in [&music_dir, &cover_dir, &lyric_dir] {
        std::fs::create_dir_all(d)
            .map_err(|e| format!("创建目录失败 [{}]: {}", d.display(), e))?;
    }

    let safe_name = sanitize_filename(&format!("{} - {}", singer_name, song_name));
    let out_path = music_dir.join(format!("{}.{}", safe_name, q.ext()));
    std::fs::write(&out_path, &decrypted)
        .map_err(|e| format!("写入文件失败 [{}]: {}", out_path.display(), e))?;

    // 6. 保存封面 (可选, 任何失败都不影响歌曲本身)
    let mut cover_path_out = String::new();
    if save_cover && !album_mid.trim().is_empty() {
        let cover_url = format!(
            "https://y.qq.com/music/photo_new/T002R500x500M000{}.jpg",
            album_mid.trim()
        );
        if let Ok(resp) = client
            .get(&cover_url)
            .header("User-Agent", ua)
            .header("Referer", "https://y.qq.com/")
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(b) = resp.bytes().await {
                    if b.len() > 1024 {
                        let cp = cover_dir.join(format!("{}.jpg", safe_name));
                        if std::fs::write(&cp, &b).is_ok() {
                            cover_path_out = cp.to_string_lossy().to_string();
                        }
                    }
                }
            }
        }
    }

    // 7. 保存歌词 (LRC, 失败不影响歌曲)
    let mut lyric_path_out = String::new();
    if let Ok(lrc) = get_lyric(&songmid, &authst, &uin).await {
        if !lrc.trim().is_empty() {
            let lp = lyric_dir.join(format!("{}.lrc", safe_name));
            if std::fs::write(&lp, lrc.as_bytes()).is_ok() {
                lyric_path_out = lp.to_string_lossy().to_string();
            }
        }
    }

    let mut msg = if downgraded {
        format!(
            "所选音质不可用，已自动降级为 {} · {}",
            q.label(),
            format_bytes(decrypted.len())
        )
    } else {
        format!("已保存 {} · {}", q.label(), format_bytes(decrypted.len()))
    };
    if !cover_path_out.is_empty() {
        msg.push_str(" · 封面");
    }
    if !lyric_path_out.is_empty() {
        msg.push_str(" · 歌词");
    }

    Ok(UnlockResult {
        success: true,
        output_path: out_path.to_string_lossy().to_string(),
        format: q.ext().to_string(),
        quality: q.label().to_string(),
        downgraded,
        size: decrypted.len() as u64,
        cover_path: cover_path_out,
        lyric_path: lyric_path_out,
        message: msg,
    })
}

fn format_bytes(n: usize) -> String {
    if n >= 1048576 {
        format!("{:.1} MB", n as f64 / 1048576.0)
    } else {
        format!("{:.0} KB", n as f64 / 1024.0)
    }
}

/// 解密字节流 (内存操作, 用于下载后直接解密)
pub fn decrypt_bytes(data: &[u8], ekey: &str) -> Result<Vec<u8>, String> {
    let key = parse_ekey(ekey).map_err(|e| e.to_string())?;
    let footer = parse(data);
    let audio_size = match &footer {
        Some(f) => f.audio_size as usize,
        None => data.len(),
    };
    let mut buf = data[..audio_size].to_vec();
    let cipher = make_cipher(key);
    cipher.decrypt(&mut buf, 0);
    Ok(buf)
}

/// 解密本地文件 (直接读文件)
pub fn decrypt_file(src: &str, dst: &str, ekey: &str) -> Result<(), String> {
    let data = std::fs::read(src).map_err(|e| e.to_string())?;
    let decrypted = decrypt_bytes(&data, ekey)?;
    std::fs::write(dst, &decrypted).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command(rename = "download_and_unlock")]
pub async fn download_and_unlock_cmd(
    app: tauri::AppHandle,
    task_id: String,
    songmid: String,
    media_mid: String,
    song_name: String,
    singer_name: String,
    album_mid: String,
    save_cover: bool,
    output_dir: String,
    authst: String,
    uin: String,
    quality: i32,
) -> Result<UnlockResult, String> {
    use tauri::Emitter;
    // 节流: 每 120ms 最多推一次进度, 避免事件风暴
    let last = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let app2 = app.clone();
    let id2 = task_id.clone();
    let progress: ProgressFn = Arc::new(move |done: u64, total: u64| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let prev = last.load(std::sync::atomic::Ordering::Relaxed);
        if now.saturating_sub(prev) < 120 && done != total {
            return;
        }
        last.store(now, std::sync::atomic::Ordering::Relaxed);
        let _ = app2.emit(
            "download-progress",
            serde_json::json!({
                "id": id2,
                "downloaded": done,
                "total": total,
            }),
        );
    });

    // 不再因为"已有同曲文件"直接跳过: 用户主动点下载时要真实重新下载,
    // 否则旧文件损坏/版本不对/缺封面歌词时会一直显示成功却修不好。
    // (批量下载与导入时仍由前端"已下载"标记和导入识别避免重复下载)
    let key = crate::library::song_key(&singer_name, &song_name);
    let mut q_authst = authst.clone();
    let mut q_uin = uin.clone();
    let mut res = download_and_unlock(
        songmid.clone(),
        media_mid.clone(),
        song_name.clone(),
        singer_name.clone(),
        album_mid.clone(),
        save_cover,
        output_dir.clone(),
        q_authst.clone(),
        q_uin.clone(),
        quality,
        progress.clone(),
    )
    .await;

    // 缓存的登录态过期/换号时 QQ 返回 104003:
    // 从正在运行的 QQ 音乐内存里重新取一次 authst 自动重试, 并通知前端更新缓存。
    // 注意 104003 也可能只是"该歌曲这一档无权限", 所以只有内存里的登录态与缓存不同才刷新;
    // 内存里没有登录态才判定为登录失效, 不再把"没有低音质"误判成登录失效。
    let mut login_missing = false;
    if let Err(e) = &res {
        if e.contains("104003") || e.contains("获取 ekey 失败") || e.contains("取 ekey 失败") {
            let st = crate::process::grab_login_state();
            if st.found && (st.authst != q_authst || st.uin != q_uin) {
                eprintln!("[dl] 缓存登录态失效(104003), 已从 QQ 音乐内存刷新并重试");
                let _ = app.emit(
                    "qq-login-refreshed",
                    serde_json::json!({
                        "authst": st.authst,
                        "uin": st.uin,
                        "vip": st.vip,
                    }),
                );
                q_authst = st.authst;
                q_uin = st.uin;
                res = download_and_unlock(
                    songmid,
                    media_mid,
                    song_name,
                    singer_name,
                    album_mid,
                    save_cover,
                    output_dir,
                    q_authst.clone(),
                    q_uin.clone(),
                    quality,
                    progress,
                )
                .await;
            } else if !st.found {
                login_missing = true;
            }
        }
    }

    let r = match res {
        Ok(r) => r,
        Err(e) => {
            if login_missing {
                return Err(format!(
                    "QQ 音乐登录态不可用（未检测到登录态，请打开并登录 QQ 音乐后点侧边栏「QQ 音乐」卡片重新检测）: {}",
                    e
                ));
            }
            return Err(e);
        }
    };
    if r.success {
        crate::library::set_local_source(&app, &r.output_path, "qq");
        // 下到了更高音质: 删掉同曲的低音质旧文件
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

    #[test]
    fn test_build_filename() {
        // CDN 上 VIP 资源是加密容器: flac -> .mflac, ogg -> .mgg
        assert_eq!(
            build_filename("003f3o1x4JSLH7", Quality::Flac),
            "F0M0003f3o1x4JSLH7.mflac"
        );
        assert_eq!(
            build_filename("003f3o1x4JSLH7", Quality::Ogg320),
            "O8M0003f3o1x4JSLH7.mgg"
        );
        assert_eq!(
            build_filename("003f3o1x4JSLH7", Quality::Ogg192),
            "O6M0003f3o1x4JSLH7.mgg"
        );
        // MP3 档正确前缀是 M800 / M500, 文件为明文 .mp3
        assert_eq!(
            build_filename("003f3o1x4JSLH7", Quality::Mp3_320),
            "M800003f3o1x4JSLH7.mp3"
        );
        assert_eq!(
            build_filename("003f3o1x4JSLH7", Quality::Mp3_128),
            "M500003f3o1x4JSLH7.mp3"
        );
        // 输出扩展名是解密后的真实格式
        assert_eq!(Quality::Flac.ext(), "flac");
        assert_eq!(Quality::Ogg320.ext(), "ogg");
        assert_eq!(Quality::Mp3_128.ext(), "mp3");
        assert!(Quality::Flac.is_encrypted());
        assert!(!Quality::Mp3_320.is_encrypted());
        assert!(!Quality::Mp3_128.is_encrypted());
    }

    #[test]
    fn test_quality_from_code_and_fallback() {
        assert_eq!(Quality::from_code(0), Quality::Flac);
        assert_eq!(Quality::from_code(1), Quality::Ogg320);
        assert_eq!(Quality::from_code(2), Quality::Ogg192);
        assert_eq!(Quality::from_code(3), Quality::Mp3_320);
        assert_eq!(Quality::from_code(4), Quality::Mp3_128);

        // 降级链: 首选永远排第一, 且覆盖全部 5 档 (含 128k MP3 兜底)
        for q in [
            Quality::Flac,
            Quality::Ogg320,
            Quality::Ogg192,
            Quality::Mp3_320,
            Quality::Mp3_128,
        ] {
            let chain = q.fallback_chain();
            assert_eq!(chain[0], q, "首选必须在第一位");
            assert_eq!(chain.len(), 5, "降级链应覆盖全部档位");
            for other in [
                Quality::Flac,
                Quality::Ogg320,
                Quality::Ogg192,
                Quality::Mp3_320,
                Quality::Mp3_128,
            ] {
                assert!(chain.contains(&other), "降级链缺档位");
            }
        }
        // 404/403 不重试直接降级
        assert!(is_not_found_err("下载失败: HTTP 404 Not Found"));
        assert!(!is_not_found_err("下载失败: HTTP 500"));
    }

    #[test]
    fn test_sanitize_filename() {
        // 合唱歌曲名常带 "/", 必须清洗成 "_" 否则会被当成子目录
        assert_eq!(
            sanitize_filename("周杰伦/A-Mei - 不该"),
            "周杰伦_A-Mei - 不该"
        );
        // 冒号 (Windows 非法) 也清洗
        assert_eq!(sanitize_filename("AC:DC - Back"), "AC_DC - Back");
        // 尾部空格/点会被 Windows 截断, 必须去掉
        assert_eq!(sanitize_filename("歌曲名... "), "歌曲名");
        // 空名兜底
        assert_eq!(sanitize_filename("  "), "unknown");
        // 超长截断 (120 字符)
        let long = "歌".repeat(200);
        assert_eq!(sanitize_filename(&long).chars().count(), 120);
    }

    #[test]
    fn test_create_dir_and_write() {
        // 验证 create_dir_all 会创建多级不存在的目录
        let base = std::env::temp_dir().join("youzi_qq_music_test_out");
        let nested = base.join("a").join("b");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&nested).expect("create_dir_all 应能创建多级目录");
        let f = nested.join("t.txt");
        std::fs::write(&f, b"ok").expect("写文件应成功");
        assert_eq!(std::fs::read(&f).unwrap(), b"ok");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 验证音质参数生效: 用 192k OGG 下载, 结果必须是 ogg 且明显小于无损
    /// cargo test --lib test_real_quality -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn test_real_quality() {
        use crate::api::search;
        use crate::process::grab_login_state;

        let st = grab_login_state();
        if !st.found {
            println!("跳过: {}", st.message);
            return;
        }
        let r = search("黄昏晓", 0, 1, 3, &st.authst, &st.uin)
            .await
            .expect("搜索失败");
        let song = r.songs[0].clone();
        let singer = song
            .singer
            .iter()
            .map(|x| x.name.clone())
            .collect::<Vec<_>>()
            .join("、");

        let dir = std::env::temp_dir().join("youzi_dl_q");
        let _ = std::fs::remove_dir_all(&dir);

        // quality=2 -> 192k OGG
        let res = download_and_unlock(
            song.mid.clone(),
            song.file.media_mid.clone(),
            format!("{}_192k", song.name),
            singer.clone(),
            song.album.mid.clone(),
            false,
            dir.to_string_lossy().to_string(),
            st.authst.clone(),
            st.uin.clone(),
            2,
            no_progress(),
        )
        .await
        .expect("下载失败");

        println!("格式={} 音质={} 降级={}", res.format, res.quality, res.downgraded);
        println!("输出={}", res.output_path);
        println!("提示={}", res.message);
        let meta = std::fs::metadata(&res.output_path).expect("文件不存在");
        println!("大小={} 字节", meta.len());

        assert_eq!(res.format, "ogg", "192k 档应输出 ogg, 实际 {}", res.format);
        assert_eq!(res.quality, "标准品质 192k");
        assert!(!res.downgraded, "192k 可用, 不该降级");
        assert!(meta.len() < 15 * 1024 * 1024, "192k 文件不该超过 15MB");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 真实端到端: 登录态 -> 搜索 -> 下载 -> 解密 -> 落盘
    /// 跑法: cargo test --lib test_real_download -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn test_real_download() {
        use crate::api::search;
        use crate::process::grab_login_state;

        let st = grab_login_state();
        if !st.found {
            println!("跳过: {}", st.message);
            return;
        }
        println!("登录态 ok, uin={}", st.uin);

        let r = search("黄昏晓", 0, 1, 5, &st.authst, &st.uin)
            .await
            .expect("搜索失败");
        assert!(!r.songs.is_empty(), "搜索结果为空");
        let song = r.songs[0].clone();
        let singer = song
            .singer
            .iter()
            .map(|x| x.name.clone())
            .collect::<Vec<_>>()
            .join("、");
        println!("选中: [{}] {} / media_mid={}", singer, song.name, song.file.media_mid);

        // 故意用一个【不存在】的多级目录, 验证 create_dir_all 自动创建
        let dir = std::env::temp_dir()
            .join("youzi_dl_test")
            .join("nested")
            .join("deep");
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("youzi_dl_test"));

        let res = download_and_unlock(
            song.mid.clone(),
            song.file.media_mid.clone(),
            song.name.clone(),
            singer.clone(),
            song.album.mid.clone(),
            true,
            dir.to_string_lossy().to_string(),
            st.authst.clone(),
            st.uin.clone(),
            0,
            no_progress(),
        )
        .await
        .expect("下载/解密失败");
        println!("输出: {}", res.output_path);
        println!("信息: {}", res.message);
        let meta = std::fs::metadata(&res.output_path).expect("输出文件不存在");
        println!("文件大小: {} 字节", meta.len());
        assert!(meta.len() > 100_000, "文件太小, 可能没解密成功");

        // 封面: 应与歌曲同名 .jpg 且可读
        println!("封面: {}", res.cover_path);
        assert!(!res.cover_path.is_empty(), "封面未保存");
        let cm = std::fs::metadata(&res.cover_path).expect("封面文件不存在");
        println!("封面大小: {} 字节", cm.len());
        assert!(cm.len() > 1024, "封面文件异常");

        // 歌词: 应保存为同名 .lrc 且含时间轴
        println!("歌词: {}", res.lyric_path);
        assert!(!res.lyric_path.is_empty(), "歌词未保存");
        let lrc = std::fs::read_to_string(&res.lyric_path).expect("歌词文件不存在");
        println!("歌词前 90 字符: {:?}", lrc.chars().take(90).collect::<String>());
        assert!(lrc.contains("[00:"), "歌词缺少时间轴");
        assert!(lrc.lines().count() > 10, "歌词行数过少");

        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("youzi_dl_test"));
    }
}
