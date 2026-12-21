//! musicex 容器 footer 解析 (移植自 tools/parse_footer.py)
//!
//! 文件结构:
//!   [ QMC2 加密音频数据 ........................ ]  filesize - 192
//!   [ musicex footer, 192 字节 .................. ]
//!       +0x00  u32   song_id
//!       +0x04  u32   quality_type1
//!       +0x08  u32   quality_type2
//!       +0x0C  60B   media_mid  (UTF-16LE, 零填充)
//!       +0x48  68B   filename   (UTF-16LE, 零填充)
//!       +0x8C  36B   padding
//!       +0xB0  4B    footer_size = 192
//!       +0xB4  4B    version = 1
//!       +0xB8  8B    magic = "musicex\0"

use serde::Serialize;

const MAGIC: &[u8; 8] = b"musicex\x00";
pub const FOOTER_SIZE: usize = 192;

#[derive(Debug, Clone, Serialize)]
pub struct Footer {
    pub filesize: u64,
    pub audio_size: u64,
    pub footer_size_field: u32,
    pub version: u32,
    pub song_id: u32,
    pub quality_type1: u32,
    pub quality_type2: u32,
    pub media_mid: String,
    pub filename: String,
}

fn u16z(buf: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i + 1 < buf.len() {
        let c = u16::from_le_bytes([buf[i], buf[i + 1]]);
        if c == 0 {
            break;
        }
        out.push(char::from_u32(c as u32).unwrap_or('\u{FFFD}'));
        i += 2;
    }
    out
}

pub fn parse(data: &[u8]) -> Option<Footer> {
    let size = data.len();
    if size < FOOTER_SIZE || &data[size - 8..] != MAGIC {
        return None;
    }
    let foot = &data[size - FOOTER_SIZE..size];

    let u32_at = |off: usize| -> u32 {
        u32::from_le_bytes([foot[off], foot[off + 1], foot[off + 2], foot[off + 3]])
    };

    Some(Footer {
        filesize: size as u64,
        audio_size: (size - FOOTER_SIZE) as u64,
        footer_size_field: u32_at(0xB0),
        version: u32_at(0xB4),
        song_id: u32_at(0x00),
        quality_type1: u32_at(0x04),
        quality_type2: u32_at(0x08),
        media_mid: u16z(&foot[0x0C..0x48]),
        filename: u16z(&foot[0x48..0x8C]),
    })
}

pub fn parse_file(path: &str) -> Result<Option<Footer>, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(parse(&data))
}

#[tauri::command(rename = "parse_footer")]
pub fn parse_footer_cmd(path: String) -> Result<Option<Footer>, String> {
    parse_file(&path)
}
