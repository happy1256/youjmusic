# -*- coding: utf-8 -*-
"""
QQ 音乐 .mflac / .mgg 一键解密

用法:
  python decrypt.py <输入.mflac> [输出.flac] [--ekey EKEY] [--authst A] [--uin U]

不带 --ekey 时自动走:
  footer -> filename + songmid -> 内存抓 authst -> GetEVkey -> 解密
"""
import json
import os
import struct
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import qmc2
from parse_footer import parse as parse_footer
from get_ekey import get_ekey

FOOTER_SIZE = 192


def decrypt_file(src, dst, ekey, chunk_report=True):
    info = parse_footer(src)
    if not info:
        raise SystemExit("不是 musicex 容器: %s" % src)

    key = qmc2.parse_ekey(ekey)
    print("[*] ekey 解码后长度 = %d 字节 -> %s" % (
        len(key), "RC4Cipher" if len(key) > 300 else "MapCipher"))

    audio_size = info["audio_size"]
    cipher = qmc2.make_cipher(key)

    t0 = time.time()
    with open(src, "rb") as f:
        data = bytearray(f.read(audio_size))

    cipher.decrypt(data, 0)          # 原地 XOR, 无返回值
    out = bytes(data)

    magic = out[:4]
    print("[*] 解密后头部 = %r" % magic)
    if magic not in (b"fLaC", b"OggS", b"ftyp", b"ID3\x03"):
        print("[!] 头部不是已知音频魔数，key 可能是错的")

    with open(dst, "wb") as f:
        f.write(out)
    dt = time.time() - t0
    print("[*] 输出 %s  %.1f MB  用时 %.1fs" % (dst, len(out) / 1048576, dt))
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    opts = {}
    for a in sys.argv[1:]:
        if a.startswith("--"):
            k, _, v = a[2:].partition("=")
            opts[k] = v

    if not args:
        print(__doc__)
        return 1
    src = args[0]
    dst = args[1] if len(args) > 1 else os.path.splitext(src)[0] + ".flac"

    ekey = opts.get("ekey")
    if not ekey:
        info = parse_footer(src)
        print("[*] footer: %s" % json.dumps(info, ensure_ascii=False))
        authst = opts.get("authst")
        uin = opts.get("uin", "2133261055")
        if not authst:
            print("[!] 需要 --authst 或 --ekey")
            return 1
        resp = get_ekey(authst, uin, info["filename"], info["media_mid"])
        item = resp["req_1"]["data"]["midurlinfo"][0]
        if item.get("result") != 0 or not item.get("ekey"):
            print("[!] 取 ekey 失败 result=%s" % item.get("result"))
            return 1
        ekey = item["ekey"]
        print("[*] 拿到 ekey, 长度 %d" % len(ekey))

    decrypt_file(src, dst, ekey)
    return 0


if __name__ == "__main__":
    sys.exit(main())
