# -*- coding: utf-8 -*-
"""
QQ 音乐 musicex 容器 footer 解析

文件结构:
  [ QMC2 加密音频数据 ........................ ]  filesize - 192
  [ musicex footer, 192 字节 .................. ]
      +0x00  u32   song_id
      +0x04  u32   quality_type1
      +0x08  u32   quality_type2
      +0x0C  60B   media_mid  (UTF-16LE, 零填充)
      +0x48  68B   filename   (UTF-16LE, 零填充)
      +0x8C  36B   padding
      +0xB0  4B    footer_size = 192 (含自身这 16 字节)
      +0xB4  4B    version = 1
      +0xB8  8B    magic = "musicex\\0"

检测: 读末尾 8 字节 == b"musicex\\x00"
"""
import struct
import sys

MAGIC = b"musicex\x00"
FOOTER_SIZE = 192


def _u16z(buf):
    """UTF-16LE 零结尾字符串"""
    s = buf.decode("utf-16-le", "ignore")
    i = s.find("\x00")
    return s[:i] if i >= 0 else s


def parse(path):
    with open(path, "rb") as f:
        data = f.read()
    size = len(data)
    if data[-8:] != MAGIC:
        return None  # 不是 musicex 容器
    foot = data[size - FOOTER_SIZE:size]
    footer_size, version = struct.unpack_from("<II", foot, 0xB0)
    return {
        "filesize": size,
        "audio_size": size - FOOTER_SIZE,
        "footer_size_field": footer_size,
        "version": version,
        "song_id": struct.unpack_from("<I", foot, 0x00)[0],
        "quality_type1": struct.unpack_from("<I", foot, 0x04)[0],
        "quality_type2": struct.unpack_from("<I", foot, 0x08)[0],
        "media_mid": _u16z(foot[0x0C:0x48]),
        "filename": _u16z(foot[0x48:0x8C]),
    }


if __name__ == "__main__":
    import json
    for p in sys.argv[1:]:
        print(json.dumps(parse(p), ensure_ascii=False, indent=2))
