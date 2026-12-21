# -*- coding: utf-8 -*-
"""
一键解锁: 抓 token -> 取 ekey -> 解密, 输出可播放的 flac/ogg

用法:
  python unlock.py "<路径.mflac>" [-o 输出.flac]

前置: QQ 音乐客户端处于登录状态并运行中 (token 只在内存里)
"""
import argparse
import ctypes
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import qmc2
from decrypt import decrypt_file
from dump_authst import (k32, find_pid, MEMORY_BASIC_INFORMATION64,
                         PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
                         MEM_COMMIT, PAGE_GUARD, READABLE)
from get_ekey import get_ekey
from parse_footer import parse as parse_footer

AUTH_RE = re.compile(rb"<authst>([0-9A-Za-z+/=_\-]{100,})</authst>")
AUTH_RE2 = re.compile(rb'"authst"\s*:\s*"([0-9A-Za-z+/=_\-]{100,})"')
UIN_RE = re.compile(rb"<qq>(\d{6,12})</qq>")


def grab_token():
    """从运行中的 QQMusic.exe 抓取出现次数最多的 authst 与对应 uin"""
    pids = find_pid("QQMusic.exe")
    if not pids:
        raise SystemExit("QQMusic.exe 未运行, 请先打开并登录 QQ 音乐")
    h = k32.OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, False, pids[0])
    auth, uins = {}, {}
    addr = 0
    mbi = MEMORY_BASIC_INFORMATION64()
    buf = ctypes.create_string_buffer(1 << 20)
    read = ctypes.c_size_t(0)
    try:
        while k32.VirtualQueryEx(h, ctypes.c_void_p(addr), ctypes.byref(mbi), ctypes.sizeof(mbi)):
            base, size = mbi.BaseAddress, mbi.RegionSize
            if size == 0:
                break
            if (mbi.State == MEM_COMMIT and mbi.Protect in READABLE
                    and not (mbi.Protect & PAGE_GUARD)):
                off = 0
                while off < size:
                    chunk = min(1 << 20, size - off)
                    if k32.ReadProcessMemory(h, ctypes.c_void_p(base + off), buf, chunk,
                                             ctypes.byref(read)):
                        data = buf.raw[:read.value]
                        for p in (AUTH_RE, AUTH_RE2):
                            for m in p.finditer(data):
                                auth[m.group(1)] = auth.get(m.group(1), 0) + 1
                        for m in UIN_RE.finditer(data):
                            uins[m.group(1)] = uins.get(m.group(1), 0) + 1
                    off += chunk
            addr = base + size
    finally:
        k32.CloseHandle(h)

    if not auth:
        raise SystemExit("内存中未找到 authst, 请确认 QQ 音乐已登录")
    best_auth = max(auth.items(), key=lambda x: x[1])[0].decode()
    best_uin = max(uins.items(), key=lambda x: x[1])[0].decode() if uins else None
    return best_auth, best_uin


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src")
    ap.add_argument("-o", "--out")
    ap.add_argument("--ekey", help="跳过 API, 直接用指定 ekey")
    ap.add_argument("--authst")
    ap.add_argument("--uin")
    a = ap.parse_args()

    info = parse_footer(a.src)
    if not info:
        raise SystemExit("不是 musicex 容器")
    print("[*] 文件: %s" % os.path.basename(a.src))
    print("[*] footer: song_id=%s mid=%s file=%s" % (
        info["song_id"], info["media_mid"], info["filename"]))

    ekey = a.ekey
    if not ekey:
        authst, uin = a.authst, a.uin
        if not authst:
            authst, uin = grab_token()
            print("[*] 已从进程内存取到 token (uin=%s)" % uin)
        resp = get_ekey(authst, uin, info["filename"], info["media_mid"])
        item = resp["req_1"]["data"]["midurlinfo"][0]
        if item.get("result") != 0 or not item.get("ekey"):
            raise SystemExit("取 ekey 失败: result=%s (账号无该资源权限?)" % item.get("result"))
        ekey = item["ekey"]
        print("[*] ekey 获取成功")

    out = a.out or os.path.splitext(a.src)[0] + ".flac"
    decrypt_file(a.src, out, ekey)
    print("\n[OK] 已生成: %s" % out)


if __name__ == "__main__":
    main()
