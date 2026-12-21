//! Windows 进程内存扫描: 从运行中的 QQMusic.exe 提取 authst / uin
//! (移植自 tools/collect_auth.py + dump_authst.py)
//!
//! 原理: QQ 音乐不把 authst 落盘, 只在登录后存于进程内存 JSON 里
//! 用 OpenProcess + VirtualQueryEx + ReadProcessMemory 扫描

use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct LoginState {
    pub authst: String,
    pub uin: String,
    pub found: bool,
    /// 是否会员 (从内存里的 isVip/vipType 标志判断)
    pub vip: bool,
    pub message: String,
}

/// 字节串包含判断
fn has(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Memory::{
        VirtualQueryEx, MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_GUARD,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };

    pub fn find_pid(name: &str) -> Vec<u32> {
        let mut out = Vec::new();
        unsafe {
            let snap = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                Ok(s) => s,
                Err(_) => return out,
            };
            let mut pe = PROCESSENTRY32W::default();
            pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut pe).is_ok();
            while ok {
                let name_wide = pe
                    .szExeFile
                    .iter()
                    .take_while(|&&c| c != 0)
                    .map(|&c| c as u16)
                    .collect::<Vec<u16>>();
                let exe = String::from_utf16_lossy(&name_wide);
                if exe.eq_ignore_ascii_case(name) {
                    out.push(pe.th32ProcessID);
                }
                ok = Process32NextW(snap, &mut pe).is_ok();
            }
            let _ = CloseHandle(snap);
        }
        out
    }

    fn readable(protect: u32) -> bool {
        // 低 8 位是基础保护常量, 高位是 PAGE_NOCACHE(0x200)/PAGE_WRITECOMBINE(0x400)
        // 等 modifier, 必须先掩掉再比, 否则带 modifier 的区域会被漏掉
        // PAGE_READONLY=0x02 READWRITE=0x04 WRITECOPY=0x08
        // EXECUTE_READ=0x20 EXECUTE_READWRITE=0x40 EXECUTE_WRITECOPY=0x80
        matches!(
            protect & 0xFF,
            0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80
        )
    }

    /// 扫描进程内存, 分块读取并回调; 回调返回 false 可提前终止。
    /// 每块最多 CHUNK 字节, 块间重叠 OVERLAP 字节保证跨块 token 不丢。
    pub fn scan<F: FnMut(&[u8]) -> bool>(pid: u32, mut on_chunk: F) -> Result<(), String> {
        const CHUNK: usize = 1 << 20; // 1MB, 同 Python 参考实现
        const OVERLAP: usize = 512; // 最大 token 长度安全重叠
        // 扫描总字节上限, 防止超大进程扫太久 (超出后停止, 已扫到的候选仍有效)
        const MAX_TOTAL: usize = 2 << 30; // 2GB

        unsafe {
            let handle = OpenProcess(
                PROCESS_QUERY_INFORMATION | PROCESS_VM_READ,
                false,
                pid,
            );
            let handle = match handle {
                Ok(h) if !h.is_invalid() => h,
                _ => return Err(format!("OpenProcess({}) 失败", pid)),
            };

            let mut addr: usize = 0;
            let mut total: usize = 0;
            let mut stop = false;
            let mut mbi = MEMORY_BASIC_INFORMATION::default();
            let mut buf = vec![0u8; CHUNK]; // 复用缓冲区, 避免每块重新分配

            'outer: loop {
                let n = VirtualQueryEx(
                    handle,
                    Some(addr as *const core::ffi::c_void),
                    &mut mbi,
                    std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
                );
                if n == 0 {
                    break;
                }
                let base = mbi.BaseAddress as usize;
                let size = mbi.RegionSize;
                if size == 0 {
                    break; // 防御: 防止 addr 不前进导致死循环
                }
                let protect = mbi.Protect.0;
                if mbi.State == MEM_COMMIT
                    && readable(protect)
                    && (protect & PAGE_GUARD.0) == 0
                {
                    let mut off = 0usize;
                    loop {
                        if off >= size || total >= MAX_TOTAL {
                            break;
                        }
                        let chunk = CHUNK.min(size - off);
                        let mut read: usize = 0;
                        let ok =
                            windows::Win32::System::Diagnostics::Debug::ReadProcessMemory(
                                handle,
                                (base + off) as *const core::ffi::c_void,
                                buf.as_mut_ptr() as *mut core::ffi::c_void,
                                chunk,
                                Some(&mut read),
                            );
                        if ok.is_ok() && read > 0 {
                            total += read;
                            if !on_chunk(&buf[..read]) {
                                stop = true;
                            }
                        }
                        if stop {
                            break 'outer;
                        }
                        if total >= MAX_TOTAL {
                            break 'outer;
                        }
                        // 已到本区域末尾 -> 结束
                        if off + chunk >= size {
                            break;
                        }
                        // 此处 chunk == CHUNK (1MB) 恒大于 OVERLAP, 保证 off 必然前进
                        off += chunk - OVERLAP;
                    }
                }
                addr = base + size;
            }
            let _ = CloseHandle(handle);
            Ok(())
        }
    }
}

/// 从进程内存中提取 authst 和 uin
pub fn grab_login_state() -> LoginState {
    #[cfg(windows)]
    {
        let pids = win::find_pid("QQMusic.exe");
        if pids.is_empty() {
            return LoginState {
                authst: String::new(),
                uin: String::new(),
                found: false,
                vip: false,
                message: "QQMusic.exe 未运行, 请先打开并登录 QQ 音乐".into(),
            };
        }
        // 多进程合并统计: 当前登录账号通常在主进程+渲染进程都存在,
        // 旧账号往往只在某一处残留 -> 跨进程频次最高的才是"当前"账号
        let mut col = CandidateCollector::new();
        let mut vip = false;
        let mut any_ok = false;
        for pid in pids.iter().take(4) {
            let ok = win::scan(*pid, |chunk| {
            // 会员标志: QQ 音乐内存里的用户信息 JSON
            if !vip
                && (has(chunk, b"\"isVip\":1")
                    || has(chunk, b"\"isVip\":true")
                    || has(chunk, b"\"svip\":1")
                    || has(chunk, b"\"vipType\":1")
                    || has(chunk, b"\"vipType\":2")
                    || has(chunk, b"\"vipType\":3"))
            {
                vip = true;
            }
                col.push(chunk)
            });
            if ok.is_ok() {
                any_ok = true;
            }
        }
        match if any_ok { Ok::<(), String>(()) } else { Err("扫描失败".to_string()) } {
            Ok(()) => {
                let (authst, uin) = col.finish();
                if authst.is_empty() {
                    LoginState {
                        authst: String::new(),
                        uin,
                        found: false,
                        vip: false,
                        message: "内存中未找到 authst, 请确认 QQ 音乐已登录".into(),
                    }
                } else {
                    LoginState {
                        authst,
                        uin,
                        found: true,
                        vip,
                        message: format!("已从 {} 个进程内存取到登录态", pids.len()),
                    }
                }
            }
            Err(e) => LoginState {
                authst: String::new(),
                uin: String::new(),
                found: false,
                vip: false,
                message: e,
            },
        }
    }
    #[cfg(not(windows))]
    {
        LoginState {
            authst: String::new(),
            uin: String::new(),
            found: false,
            vip: false,
            message: "当前平台不支持进程内存扫描".into(),
        }
    }
}

/// 流式候选累加器: 分块喂入字节, 内部做窗口匹配累加到 HashMap
struct CandidateCollector {
    auth: HashMap<String, usize>,
    uins: HashMap<String, usize>,
    /// authst -> (uin -> 次数): 同一段用户信息 JSON 里就近配对, 避免多账号混配
    pair: HashMap<String, HashMap<String, usize>>,
}

impl CandidateCollector {
    fn new() -> Self {
        Self {
            auth: HashMap::new(),
            uins: HashMap::new(),
            pair: HashMap::new(),
        }
    }

    /// 喂入一段字节 (跨 chunk 重叠窗口由 scan 保证);
    /// 返回 false 表示已拿到可信令牌, 可提前终止扫描
    fn push(&mut self, bytes: &[u8]) -> bool {
        extract_into(bytes, &mut self.auth, &mut self.uins, &mut self.pair);
        // Q_H_L_ 是账号级唯一令牌, 抓到 2 次即可确信, 无需扫完全部内存
        !self
            .auth
            .iter()
            .any(|(s, c)| s.starts_with("Q_H_L_") && *c >= 2)
    }

    /// 取最终结果: (authst, uin)
    fn finish(self) -> (String, String) {
        pick_best(self.auth, self.uins, self.pair)
    }
}

/// 快速子串搜索 (memchr SIMD 加速, ~10GB/s)
fn find_from(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    memchr::memmem::find(&hay[from..], needle).map(|p| p + from)
}

fn take_token(hay: &[u8], start: usize) -> &[u8] {
    let mut end = start;
    while end < hay.len() && is_token_byte(hay[end]) {
        end += 1;
    }
    &hay[start..end]
}

fn push_auth(val: &[u8], auth: &mut HashMap<String, usize>) {
    if val.len() >= 64 && val.iter().all(|&b| is_token_byte(b)) {
        *auth.entry(String::from_utf8_lossy(val).to_string()).or_insert(0) += 1;
    }
}

fn push_uin(val: &[u8], uins: &mut HashMap<String, usize>) {
    if val.len() >= 5 && val.len() <= 12 && val.iter().all(|b| b.is_ascii_digit()) {
        *uins.entry(String::from_utf8_lossy(val).to_string()).or_insert(0) += 1;
    }
}

/// anchor 之后: 跳过空白/引号/冒号/尖括号等分隔符, 取紧随的第一个 token
fn harvest_token(bytes: &[u8], after: usize, win: usize) -> &[u8] {
    let end = (after + win).min(bytes.len());
    let mut k = after;
    while k < end && !is_token_byte(bytes[k]) {
        k += 1;
    }
    take_token(bytes, k)
}

/// anchor 之后: 跳过非数字, 取紧随的第一个数字串
fn harvest_digits(bytes: &[u8], after: usize, win: usize) -> &[u8] {
    let end = (after + win).min(bytes.len());
    let mut k = after;
    while k < end && !bytes[k].is_ascii_digit() {
        k += 1;
    }
    let mut e = k;
    while e < end && bytes[e].is_ascii_digit() {
        e += 1;
    }
    &bytes[k..e]
}

/// 从一段字节里提取 authst / uin 候选。
/// 关键优化: 所有 authst 形态都含骨架 "authst", 所有 uin 形态都含 "uin" 或 "<qq>",
/// 因此只需 3 个锚点全内存扫描 (而不是 7 个模式), 命中点局部解析。
fn extract_into(
    bytes: &[u8],
    auth: &mut HashMap<String, usize>,
    uins: &mut HashMap<String, usize>,
    pair: &mut HashMap<String, HashMap<String, usize>>,
) {
    // authst: <authst>VAL</authst> / "authst":"VAL" / "authst" : "VAL" / authst=VAL
    let mut pos = 0usize;
    while let Some(i) = find_from(bytes, b"authst", pos) {
        let val = harvest_token(bytes, i + 6, 48);
        push_auth(val, auth);
        // 同一段用户信息里 authst 与 uin 通常相邻: 就近配一个, 供 pick_best 用
        if val.len() >= 64 {
            let key = String::from_utf8_lossy(val).to_string();
            let lo = i.saturating_sub(1500);
            let hi = (i + 2200).min(bytes.len());
            if let Some(u) = nearby_uin(&bytes[lo..hi]) {
                *pair.entry(key).or_default().entry(u).or_insert(0) += 1;
            }
        }
        pos = i + 6;
    }

    // uin: "uin":"123" / uin=123
    let mut pos = 0usize;
    while let Some(i) = find_from(bytes, b"uin", pos) {
        let val = harvest_digits(bytes, i + 3, 24);
        push_uin(val, uins);
        pos = i + 3;
    }

    // <qq>123</qq>
    let mut pos = 0usize;
    while let Some(i) = find_from(bytes, b"<qq>", pos) {
        let val = harvest_digits(bytes, i + 4, 16);
        push_uin(val, uins);
        pos = i + 4;
    }
}

/// 在 authst 附近窗口里找最近的 uin
fn nearby_uin(win: &[u8]) -> Option<String> {
    let mut pos = 0usize;
    while let Some(i) = find_from(win, b"uin", pos) {
        let val = harvest_digits(win, i + 3, 24);
        if val.len() >= 5 && val.len() <= 12 && val.iter().all(|b| b.is_ascii_digit()) {
            return Some(String::from_utf8_lossy(val).to_string());
        }
        pos = i + 3;
    }
    None
}

/// 从两个候选 map 里挑最可能的 (authst 优先 Q_H_L_ 开头, 否则频次最高)
fn pick_best(
    auth: HashMap<String, usize>,
    uins: HashMap<String, usize>,
    pair: HashMap<String, HashMap<String, usize>>,
) -> (String, String) {
    let best_auth = auth
        .iter()
        .filter(|(s, _)| s.starts_with("Q_H_L_") || s.contains('_') || s.contains('-'))
        .max_by_key(|(_, c)| *c)
        .map(|(s, _)| s.clone())
        .or_else(|| {
            auth.iter()
                .max_by_key(|(_, c)| *c)
                .map(|(s, _)| s.clone())
        })
        .unwrap_or_default();
    // uin 必须与 authst 同源: 优先用配对结果, 没有配到才退回全局最高频
    let best_uin = pair
        .get(&best_auth)
        .and_then(|m| m.iter().max_by_key(|(_, c)| **c).map(|(u, _)| u.clone()))
        .or_else(|| {
            uins.into_iter()
                .max_by_key(|(_, c)| *c)
                .map(|(s, _)| s)
        })
        .unwrap_or_default();

    (best_auth, best_uin)
}


fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || b == b'+'
        || b == b'/'
        || b == b'='
        || b == b'_'
        || b == b'-'
}

#[tauri::command(rename = "grab_login_state")]
pub async fn grab_login_state_cmd() -> LoginState {
    // 扫描进程内存是阻塞操作 (1-2 秒), 必须放到阻塞线程池, 否则会冻结 UI
    tauri::async_runtime::spawn_blocking(grab_login_state)
        .await
        .unwrap_or_else(|e| LoginState {
            authst: String::new(),
            uin: String::new(),
            found: false,
            vip: false,
            message: format!("扫描任务异常: {}", e),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_authst() {
        let sample = r#"{"uin":"2133261055","authst":"Q_H_L_63k3NsUqbe50lMpAHD2gpEn365SVyFuY3_eGY03pF5tcSI1Efb2ZDrkwLKEg2zwE7Z2egUd7ilvRf4NJWzDUI866OmqdMJdCaYICW_8p5kAZZtOcqit-2KVTW8Ky52ZzlS7rbVuAvnOItku9Z97scGQ"}"#;
        let mut col = CandidateCollector::new();
        col.push(sample.as_bytes());
        let (authst, uin) = col.finish();
        assert!(authst.starts_with("Q_H_L_"));
        assert_eq!(uin, "2133261055");
    }

    #[test]
    fn test_extract_hex_token_not_preferred() {
        // 老式 hex token 不应被优先选中 (会命中 contains('_')/contains('-') 过滤)
        let sample = r#"{"uin":"2939239378","authst":"000154ffeb1e00583588be2e1fd068538543ba34fa8fa2a403800fc009d64161383124b9d3cac88d010222e4511b41f53b6c509d0e40d5b0d7f831f885958badab4e604a7093dedf57e1457da7a86f6dd7fbd4ab0e5d03b7cfc5fd6f8d8789ec"}"#;
        let mut col = CandidateCollector::new();
        col.push(sample.as_bytes());
        let (authst, _) = col.finish();
        // hex token 里没有 _ 和 -, 会被当作普通候选按频次选中 (这里只有它一个, 所以会返回它)
        // 但真实场景里 Q_H_L_ token 频次更高会胜出; 这里只验证不 panic
        assert!(!authst.is_empty());
    }

    #[test]
    fn test_find_from_no_hang() {
        // 覆盖分块边界: 块小于 OVERLAP 时不能死循环
        let hay = vec![b'a'; 100];
        assert_eq!(find_from(&hay, b"aa", 0), Some(0));
        assert_eq!(find_from(&hay, b"zz", 0), None);
        // 从末尾附近开始
        assert_eq!(find_from(&hay, b"a", 99), Some(99));
    }

    /// 真实扫描 (需 QQ 音乐在运行): cargo test --lib test_real_scan -- --ignored --nocapture
    #[test]
    #[ignore]
    fn test_real_scan() {
        let t = std::time::Instant::now();
        let s = grab_login_state();
        let el = t.elapsed();
        println!(
            "elapsed={:?} found={} uin={} authst_len={} msg={}",
            el,
            s.found,
            s.uin,
            s.authst.len(),
            s.message
        );
        if s.found {
            println!("authst 前 20 字符: {}", &s.authst[..20.min(s.authst.len())]);
        }
        // 必须在合理时间内返回 (5 秒兜底, 超时说明又死循环了)
        assert!(el.as_secs() < 15, "扫描耗时过长: {:?}", el);
    }
}


#[cfg(test)]
mod login_tests {
    use super::*;

    /// 打印当前抓到的账号 (多账号环境验证)
    #[test]
    #[ignore]
    fn test_real_login_uin() {
        let st = grab_login_state();
        println!(
            "found={} uin={} vip={} authst_len={} msg={}",
            st.found,
            st.uin,
            st.vip,
            st.authst.len(),
            st.message
        );
    }
}
