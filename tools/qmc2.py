# -*- coding: utf-8 -*-
"""
QQ 音乐 QMC2 解密器 (pure python, 无第三方依赖)

管线:
  ekey(base64) -> parse_ekey -> 流密钥
      -> keylen > 300 ? RC4Cipher : MapCipher
      -> 逐字节 XOR 还原 FLAC/OGG

算法要点 (逆向自 QQMusicCommon.dll + CommonFunction.dll):
  * 密钥调度是把 key 长度当作模数的 RC4 变体 (不是 256)
  * 前 0x80 字节走"查表"快路径, 之后每 0x1400 字节一段,
    每段起点由 key 累积乘积 hash 做浮点除法算出一个伪随机 skip 长度,
    丢弃 skip 个 keystream 字节再开始 XOR —— 这是腾讯加的"随机偏移"反分析
"""
import base64
import math
import struct
import sys

M32 = 0xFFFFFFFF
M64 = 0xFFFFFFFFFFFFFFFF
TEA_DELTA = 0x9E3779B9
TEA_ROUNDS = 16
FIRST_SEGMENT_SIZE = 0x80
SEGMENT_SIZE = 0x1400
ENCV2_PREFIX = b"QQMusic EncV2,Key:"
ENCV2_STAGE1_KEY = b"386ZJYy7d3j9w2U7"
ENCV2_STAGE2_KEY = b"217a3f691f76e937"


class TeaError(Exception):
    pass


class QmcError(Exception):
    pass


# ---------------- 腾讯 TEA (CBC 帧: PadLen+Padding+Salt+Body+Zero7) ----------------
def _tea_key_ints(key16):
    if len(key16) != 16:
        raise TeaError("TEA key 必须 16 字节")
    return [struct.unpack(">I", key16[i:i + 4])[0] for i in range(0, 16, 4)]


def _tea_ecb_decrypt(block, k):
    y = (block >> 32) & M32
    z = block & M32
    s = (TEA_DELTA * TEA_ROUNDS) & M32
    for _ in range(TEA_ROUNDS):
        z = (z - ((((y << 4) + k[2]) & M32) ^ ((y + s) & M32) ^ ((y >> 5) + k[3]))) & M32
        y = (y - ((((z << 4) + k[0]) & M32) ^ ((z + s) & M32) ^ ((z >> 5) + k[1]))) & M32
        s = (s - TEA_DELTA) & M32
    return ((y << 32) | z) & M64


def tc_tea_decrypt(cipher, key16):
    if len(cipher) < 16 or len(cipher) % 8 != 0:
        raise TeaError("非法 TEA 密文长度: %d" % len(cipher))
    k = _tea_key_ints(key16)
    plain = bytearray()
    iv1 = iv2 = 0
    for i in range(0, len(cipher), 8):
        c = struct.unpack(">Q", cipher[i:i + 8])[0]
        d = _tea_ecb_decrypt(c ^ iv2, k)
        plain += struct.pack(">Q", d ^ iv1)
        iv1, iv2 = c, d
    end = len(plain) - 7
    if any(plain[end:]):
        raise TeaError("TEA zero-check 失败")
    pad = plain[0] & 0x7
    start = 1 + pad + 2
    return bytes(plain[start:end])


def simple_make_key(seed, n):
    return bytes((int(abs(math.tan(seed + i * 0.1)) * 100.0) & 0xFF) for i in range(n))


def derive_tea_key(ekey_header):
    smk = simple_make_key(106, 8)
    out = bytearray(16)
    for i in range(16):
        out[i] = smk[i // 2] if i % 2 == 0 else ekey_header[i // 2]
    return bytes(out)


def parse_ekey(ekey):
    """ekey -> QMC2 流密钥; 兼容 EncV2 双包 / EncV1 / API 原生密钥"""
    s = ekey.strip("\x00").strip()
    if not s:
        raise QmcError("ekey 为空")
    raw = base64.b64decode(s + "=" * (-len(s) % 4))
    if raw.startswith(ENCV2_PREFIX):
        blob = raw[len(ENCV2_PREFIX):]
        stage1 = tc_tea_decrypt(blob, ENCV2_STAGE1_KEY)
        stage2 = tc_tea_decrypt(stage1, ENCV2_STAGE2_KEY)
        raw = base64.b64decode(stage2 + b"=" * (-len(stage2) % 4))
    if len(raw) < 8:
        raise QmcError("解码后密钥过短: %d" % len(raw))
    header, body = raw[:8], raw[8:]
    if not body:
        return header
    try:
        tail = tc_tea_decrypt(body, derive_tea_key(header))
    except TeaError:
        return raw          # API 直接给原生密钥, 不套 TEA
    return header + tail


# ---------------- QMC2 两种 cipher ----------------
def _rot8(v, i):
    r = (i + 4) % 8
    return ((v << r) | (v >> r)) & 0xFF


class MapCipher:
    """keylen <= 300: 位置相关的查表 XOR"""
    def __init__(self, key):
        self.key = key
        self.n = len(key)

    def decrypt(self, buf, offset=0):
        key, n = self.key, self.n
        for i in range(len(buf)):
            o = offset + i
            if o > 0x7FFF:
                o %= 0x7FFF
            idx = (o * o + 71214) % n
            buf[i] ^= _rot8(key[idx], idx & 0x7)


class RC4Cipher:
    """keylen > 300: 模 keylen 的 RC4 变体 + 每段随机 skip"""
    def __init__(self, key):
        self.key = key
        self.n = n = len(key)
        s = bytearray(i & 0xFF for i in range(n))
        j = 0
        for i in range(n):
            j = (s[i] + j + key[i % n]) % n
            s[i], s[j] = s[j], s[i]
        self.s = s
        h = 1
        for v in key:
            if v == 0:
                continue
            nh = (h * v) & M32
            if nh == 0 or nh <= h:
                break
            h = nh
        self.hash = h

    def _segkey(self, seg_id, seed):
        div = (seg_id + 1) * seed
        val = float("inf") if div == 0 else float(self.hash) / float(div) * 100.0
        if math.isinf(val):
            val = float(M64)
        return int(val)

    def decrypt(self, buf, offset=0):
        n, key = self.n, self.key
        i = 0
        total = len(buf)
        if offset < FIRST_SEGMENT_SIZE:
            cnt = min(total, FIRST_SEGMENT_SIZE - offset)
            for _ in range(cnt):
                k1 = key[offset % n]
                k2 = self._segkey(offset, k1) % n
                buf[i] ^= key[k2]
                offset += 1
                i += 1
        while i < total:
            seg_id = offset // SEGMENT_SIZE
            seg_small = seg_id & 0x1FF
            skip = (self._segkey(seg_id, key[seg_small]) & 0x1FF) + (offset % SEGMENT_SIZE)
            s = bytearray(self.s)
            j = k = 0
            for _ in range(skip):
                j = (j + 1) % n
                k = (s[j] + k) % n
                s[j], s[k] = s[k], s[j]
            cnt = min(total - i, SEGMENT_SIZE - (offset % SEGMENT_SIZE))
            for _ in range(cnt):
                j = (j + 1) % n
                k = (s[j] + k) % n
                s[j], s[k] = s[k], s[j]
                buf[i] ^= s[(s[j] + s[k]) % n]
                i += 1
                offset += 1


def make_cipher(key):
    return RC4Cipher(key) if len(key) > 300 else MapCipher(key)
