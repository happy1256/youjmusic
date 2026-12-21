# -*- coding: utf-8 -*-
"""
在 QQMusic.exe 内存里定位指定 songmid 关联的 ekey

做法: 找到所有包含 songmid 的内存块, 在该块内向后 8KB 范围内搜 "ekey",
      把候选 ekey 全部打印出来 (同一块内的 JSON 响应里 songmid 和 ekey 相邻)
"""
import ctypes
import re
import sys

sys.path.insert(0, r"D:\pythonspider\youzi-new\qq_music\tools")
from dump_authst import (k32, find_pid, MEMORY_BASIC_INFORMATION64,
                         PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
                         MEM_COMMIT, PAGE_GUARD, READABLE)

EKEY_RE = re.compile(rb'"ekey"\s*:\s*"([A-Za-z0-9+/=]{20,})"')


def scan(pid, needle, window=8192):
    h = k32.OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, False, pid)
    if not h:
        raise OSError("OpenProcess failed")
    out = []
    addr = 0
    mbi = MEMORY_BASIC_INFORMATION64()
    buf = ctypes.create_string_buffer(1 << 20)
    read = ctypes.c_size_t(0)
    seen = set()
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
                        for p in [m.start() for m in re.finditer(re.escape(needle), data)]:
                            seg = data[p:p + window]
                            for m in EKEY_RE.finditer(seg):
                                k = m.group(1)
                                if k in seen:
                                    continue
                                seen.add(k)
                                # 同一 JSON 里的 result / filename 佐证
                                around = data[max(0, p - 200):p + window]
                                fn = re.search(rb'"filename"\s*:\s*"([^"]+)"', around)
                                res = re.search(rb'"result"\s*:\s*(-?\d+)', around)
                                out.append({
                                    "addr": hex(base + off + p + m.start()),
                                    "ekey": k.decode(),
                                    "len": len(k),
                                    "filename": fn.group(1).decode() if fn else None,
                                    "result": int(res.group(1)) if res else None,
                                })
                    off += chunk
            addr = base + size
    finally:
        k32.CloseHandle(h)
    return out


if __name__ == "__main__":
    mid = sys.argv[1] if len(sys.argv) > 1 else "000ofRJ546eWDe"
    pids = find_pid("QQMusic.exe")
    if not pids:
        print("QQMusic.exe not running")
        sys.exit(1)
    hits = scan(pids[0], mid.encode())
    import json
    print(json.dumps(hits, ensure_ascii=False, indent=2))
    print("total:", len(hits))
