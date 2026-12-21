//! QMC2 解密算法 (移植自 tools/qmc2.py)
//!
//! 管线: ekey(base64) -> parse_ekey -> 流密钥
//!     -> keylen > 300 ? RC4Cipher : MapCipher
//!     -> 逐字节 XOR 还原 FLAC/OGG
//!
//! 算法要点 (逆向自 QQMusicCommon.dll + CommonFunction.dll):
//!   * 密钥调度是把 key 长度当作模数的 RC4 变体 (不是 256)
//!   * 前 0x80 字节走"查表"快路径, 之后每 0x1400 字节一段,
//!     每段起点由 key 累积乘积 hash 做浮点除法算出一个伪随机 skip 长度

use base64::Engine;

const M32: u64 = 0xFFFF_FFFF;
const M64: u64 = 0xFFFF_FFFF_FFFF_FFFF;
const TEA_DELTA: u64 = 0x9E37_79B9;
const TEA_ROUNDS: u64 = 16;
const FIRST_SEGMENT_SIZE: usize = 0x80;
const SEGMENT_SIZE: usize = 0x1400;
const ENCV2_PREFIX: &[u8] = b"QQMusic EncV2,Key:";
const ENCV2_STAGE1_KEY: &[u8] = b"386ZJYy7d3j9w2U7";
const ENCV2_STAGE2_KEY: &[u8] = b"217a3f691f76e937";

#[derive(Debug)]
pub enum QmcError {
    EmptyEkey,
    TooShortKey(usize),
    InvalidTea,
    InvalidBase64,
}

impl std::fmt::Display for QmcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QmcError::EmptyEkey => write!(f, "ekey 为空"),
            QmcError::TooShortKey(n) => write!(f, "解码后密钥过短: {n}"),
            QmcError::InvalidTea => write!(f, "TEA 解密失败"),
            QmcError::InvalidBase64 => write!(f, "base64 解码失败"),
        }
    }
}

impl std::error::Error for QmcError {}

fn tea_key_ints(key16: &[u8]) -> [u32; 4] {
    let mut k = [0u32; 4];
    for (i, chunk) in key16.chunks(4).enumerate() {
        k[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    k
}

fn tea_ecb_decrypt(block: u64, k: &[u32; 4]) -> u64 {
    let mut y = ((block >> 32) & M32) as u32;
    let mut z = (block & M32) as u32;
    let mut s = ((TEA_DELTA * TEA_ROUNDS) & M32) as u32;
    for _ in 0..TEA_ROUNDS {
        z = z.wrapping_sub(
            (y.wrapping_shl(4).wrapping_add(k[2]))
                ^ (y.wrapping_add(s))
                ^ (y.wrapping_shr(5).wrapping_add(k[3])),
        );
        y = y.wrapping_sub(
            (z.wrapping_shl(4).wrapping_add(k[0]))
                ^ (z.wrapping_add(s))
                ^ (z.wrapping_shr(5).wrapping_add(k[1])),
        );
        s = s.wrapping_sub(TEA_DELTA as u32);
    }
    ((y as u64) << 32) | (z as u64)
}

fn tc_tea_decrypt(cipher: &[u8], key16: &[u8]) -> Result<Vec<u8>, QmcError> {
    if cipher.len() < 16 || cipher.len() % 8 != 0 {
        return Err(QmcError::InvalidTea);
    }
    let k = tea_key_ints(key16);
    let mut plain = Vec::with_capacity(cipher.len());
    let (mut iv1, mut iv2) = (0u64, 0u64);
    for chunk in cipher.chunks(8) {
        let c = u64::from_be_bytes(chunk.try_into().unwrap());
        let d = tea_ecb_decrypt(c ^ iv2, &k);
        plain.extend_from_slice(&(d ^ iv1).to_be_bytes());
        iv1 = c;
        iv2 = d;
    }
    let end = plain.len() - 7;
    if plain[end..].iter().any(|&b| b != 0) {
        return Err(QmcError::InvalidTea);
    }
    let pad = (plain[0] & 0x7) as usize;
    let start = 1 + pad + 2;
    Ok(plain[start..end].to_vec())
}

fn simple_make_key(seed: f64, n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| ((seed + i as f64 * 0.1).tan().abs() * 100.0) as i64 as u8)
        .collect()
}

fn derive_tea_key(ekey_header: &[u8]) -> Vec<u8> {
    let smk = simple_make_key(106.0, 8);
    let mut out = vec![0u8; 16];
    for i in 0..16 {
        out[i] = if i % 2 == 0 {
            smk[i / 2]
        } else {
            ekey_header[i / 2]
        };
    }
    out
}

/// ekey -> QMC2 流密钥; 兼容 EncV2 双包 / EncV1 / API 原生密钥
pub fn parse_ekey(ekey: &str) -> Result<Vec<u8>, QmcError> {
    let s = ekey.trim_matches('\0').trim();
    if s.is_empty() {
        return Err(QmcError::EmptyEkey);
    }
    let padded = if s.len() % 4 == 0 {
        s.to_string()
    } else {
        format!("{}{}", s, "=".repeat(4 - s.len() % 4))
    };
    let mut raw = base64::engine::general_purpose::STANDARD
        .decode(&padded)
        .map_err(|_| QmcError::InvalidBase64)?;

    if raw.starts_with(ENCV2_PREFIX) {
        let blob = raw[ENCV2_PREFIX.len()..].to_vec();
        let stage1 = tc_tea_decrypt(&blob, ENCV2_STAGE1_KEY)?;
        let stage2 = tc_tea_decrypt(&stage1, ENCV2_STAGE2_KEY)?;
        let sp = if stage2.len() % 4 == 0 {
            stage2
        } else {
            let mut sp = stage2;
            sp.extend(vec![b'='; 4 - sp.len() % 4]);
            sp
        };
        raw = base64::engine::general_purpose::STANDARD
            .decode(&sp)
            .map_err(|_| QmcError::InvalidBase64)?;
    }

    if raw.len() < 8 {
        return Err(QmcError::TooShortKey(raw.len()));
    }
    let (header, body) = (&raw[..8], &raw[8..]);
    if body.is_empty() {
        return Ok(header.to_vec());
    }
    match tc_tea_decrypt(body, &derive_tea_key(header)) {
        Ok(tail) => {
            let mut out = header.to_vec();
            out.extend(tail);
            Ok(out)
        }
        Err(_) => Ok(raw), // API 直接给原生密钥, 不套 TEA
    }
}

fn rot8(v: u8, i: usize) -> u8 {
    let r = (i + 4) % 8;
    (v << r) | (v >> r)
}

/// keylen <= 300: 位置相关的查表 XOR
pub struct MapCipher {
    key: Vec<u8>,
    n: usize,
}

impl MapCipher {
    pub fn new(key: Vec<u8>) -> Self {
        let n = key.len();
        Self { key, n }
    }

    pub fn decrypt(&self, buf: &mut [u8], offset: usize) {
        let key = &self.key;
        let n = self.n;
        for (i, b) in buf.iter_mut().enumerate() {
            let mut o = offset + i;
            if o > 0x7FFF {
                o %= 0x7FFF;
            }
            let idx = (o * o + 71214) % n;
            *b ^= rot8(key[idx], idx & 0x7);
        }
    }
}

/// keylen > 300: 模 keylen 的 RC4 变体 + 每段随机 skip
pub struct RC4Cipher {
    key: Vec<u8>,
    n: usize,
    s: Vec<u8>,
    hash: u64,
}

impl RC4Cipher {
    pub fn new(key: Vec<u8>) -> Self {
        let n = key.len();
        let mut s: Vec<u8> = (0..n).map(|i| (i & 0xFF) as u8).collect();
        let mut j = 0usize;
        for i in 0..n {
            j = (s[i] as usize + j + key[i % n] as usize) % n;
            s.swap(i, j);
        }
        let mut h: u64 = 1;
        for &v in &key {
            if v == 0 {
                continue;
            }
            let nh = (h * v as u64) & M32;
            if nh == 0 || nh <= h {
                break;
            }
            h = nh;
        }
        Self { key, n, s, hash: h }
    }

    fn segkey(&self, seg_id: usize, seed: u8) -> usize {
        let div = (seg_id + 1) as u64 * seed as u64;
        let val = if div == 0 {
            f64::INFINITY
        } else {
            (self.hash as f64) / (div as f64) * 100.0
        };
        let v = if val.is_infinite() { M64 as f64 } else { val };
        v as usize
    }

    pub fn decrypt(&self, buf: &mut [u8], offset: usize) {
        let n = self.n;
        let key = &self.key;
        let mut i = 0usize;
        let total = buf.len();
        let mut off = offset;

        // 第一段 0x80 快路径
        if off < FIRST_SEGMENT_SIZE {
            let cnt = total.min(FIRST_SEGMENT_SIZE - off);
            for _ in 0..cnt {
                let k1 = key[off % n];
                let k2 = self.segkey(off, k1) % n;
                buf[i] ^= key[k2];
                off += 1;
                i += 1;
            }
        }

        // 后续每 0x1400 一段
        while i < total {
            let seg_id = off / SEGMENT_SIZE;
            let seg_small = seg_id & 0x1FF;
            let skip = (self.segkey(seg_id, key[seg_small]) & 0x1FF) + (off % SEGMENT_SIZE);

            let mut s = self.s.clone();
            let mut j = 0usize;
            let mut k = 0usize;
            for _ in 0..skip {
                j = (j + 1) % n;
                k = (s[j] as usize + k) % n;
                s.swap(j, k);
            }
            let cnt = (total - i).min(SEGMENT_SIZE - (off % SEGMENT_SIZE));
            for _ in 0..cnt {
                j = (j + 1) % n;
                k = (s[j] as usize + k) % n;
                s.swap(j, k);
                buf[i] ^= s[(s[j] as usize + s[k] as usize) % n];
                i += 1;
                off += 1;
            }
        }
    }
}

pub enum Cipher {
    Map(MapCipher),
    Rc4(RC4Cipher),
}

pub fn make_cipher(key: Vec<u8>) -> Cipher {
    if key.len() > 300 {
        Cipher::Rc4(RC4Cipher::new(key))
    } else {
        Cipher::Map(MapCipher::new(key))
    }
}

impl Cipher {
    pub fn decrypt(&self, buf: &mut [u8], offset: usize) {
        match self {
            Cipher::Map(c) => c.decrypt(buf, offset),
            Cipher::Rc4(c) => c.decrypt(buf, offset),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ekey_decodes() {
        // 用之前的真实 ekey 前缀验证能解码
        let ekey = "OXg1N0FkZm5fdiKQh+mIlC2BmhrTrP6Ep8RqKZKM9aB/vDDB4ydYiDcWGlwSfWNpMWMNf/m/Jjz/5+C6aIQnmMT4xImU6R5OKq1SgvzfQ8HDPFI1RdMDyuedy+3lEE5wiz3Wgzxn9ttIhlnVccpX80IDUZ/cRx9qk46xnVZ5VelIAlGou0g8RuIIfbrzbn7pDtFHw63x3/F3SIf/HzJ9lj2hqcsNWIHo+1Ku+YxuhB1tnv7Yj1QQpOU9UOgtT1P9CUDHNIASdXMiBO12t9ZrtlJbow5Qbhc8DiXhiXbXlwfsUnD1auDt19OWvT5WDC1nSI/C9iYfPt5OCuE+PvVkSBrAZ0EXX/UUg2Jn4ZAvVUppuMiOXBCxIObQvXXnsVUIfwQMnPltlILwThbHNfXmKLM4bDKI7xIncttO9WvEf7MAUMPFHKpHVOuNo8I8haxIKXgabaGzz9FArI5uCCQpTy+EO4mrSlGnEKppUOwI5+jYTdFH/qHJf7Qnqd38Xt3G9Vu12MUKnNeTdRubVWdfer/z+aGgdtUcnBNdrfCqzKCwt6DqQ+NjZn6OFQ3cPw95P5Kkf8nvK5iqej2hwSbFW6zZ6E0cLPLO741S2QwQGpZt+ZL6aCRsYp8VKLp0yEyVmjIxwog92V039/nXPANyUAoGjELzMBg4xK3AXuWDa2UewlJLnAs4ARC21R6KeMu7";
        let key = parse_ekey(ekey).unwrap();
        assert!(key.len() > 300, "期望 RC4 长密钥, 实际 {}", key.len());
    }

    #[test]
    fn test_decrypt_matches_python() {
        // 与 Python 参考实现对拍: 解密真实文件, 对比 SHA256
        let ekey = "OXg1N0FkZm5fdiKQh+mIlC2BmhrTrP6Ep8RqKZKM9aB/vDDB4ydYiDcWGlwSfWNpMWMNf/m/Jjz/5+C6aIQnmMT4xImU6R5OKq1SgvzfQ8HDPFI1RdMDyuedy+3lEE5wiz3Wgzxn9ttIhlnVccpX80IDUZ/cRx9qk46xnVZ5VelIAlGou0g8RuIIfbrzbn7pDtFHw63x3/F3SIf/HzJ9lj2hqcsNWIHo+1Ku+YxuhB1tnv7Yj1QQpOU9UOgtT1P9CUDHNIASdXMiBO12t9ZrtlJbow5Qbhc8DiXhiXbXlwfsUnD1auDt19OWvT5WDC1nSI/C9iYfPt5OCuE+PvVkSBrAZ0EXX/UUg2Jn4ZAvVUppuMiOXBCxIObQvXXnsVUIfwQMnPltlILwThbHNfXmKLM4bDKI7xIncttO9WvEf7MAUMPFHKpHVOuNo8I8haxIKXgabaGzz9FArI5uCCQpTy+EO4mrSlGnEKppUOwI5+jYTdFH/qHJf7Qnqd38Xt3G9Vu12MUKnNeTdRubVWdfer/z+aGgdtUcnBNdrfCqzKCwt6DqQ+NjZn6OFQ3cPw95P5Kkf8nvK5iqej2hwSbFW6zZ6E0cLPLO741S2QwQGpZt+ZL6aCRsYp8VKLp0yEyVmjIxwog92V039/nXPANyUAoGjELzMBg4xK3AXuWDa2UewlJLnAs4ARC21R6KeMu7";
        let path = "C:/Users/youzi/Music/VipSongsDownload/王心凌 - 黄昏晓.mflac";
        let data = match std::fs::read(path) {
            Ok(d) => d,
            Err(_) => {
                eprintln!("跳过: 文件不存在 {}", path);
                return;
            }
        };
        let key = parse_ekey(ekey).unwrap();
        let audio_size = data.len() - 192;
        let mut buf = data[..audio_size].to_vec();
        let cipher = make_cipher(key);
        cipher.decrypt(&mut buf, 0);

        // 头部必须是 fLaC
        assert_eq!(&buf[..4], b"fLaC", "解密后头部不是 FLAC");
        assert_eq!(buf.len(), 29441710, "解密后长度不符");

        // SHA256 对拍 Python 参考值
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(&buf);
        let digest = hasher.finalize();
        let hex = digest.iter().map(|b| format!("{:02x}", b)).collect::<String>();
        assert_eq!(
            hex,
            "25f4c2e02a940486255617701b2b7f038eec3461ec421206b32df45e9210e4a9",
            "Rust 解密结果与 Python 参考实现不一致"
        );
    }
}
