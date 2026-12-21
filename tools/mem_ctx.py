# -*- coding: utf-8 -*-
"""在进程内存里搜索任意字节串, 打印命中点前后上下文 (排障用)"""
import ctypes
import ctypes.wintypes as wt
import sys

sys.path.insert(0, r"D:\pythonspider\youzi-new\qq_music\tools")
from dump_authst import (k32, find_pid, MEMORY_BASIC_INFORMATION64,
                         PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
                         MEM_COMMIT, PAGE_GUARD, READABLE)


def scan_ctx(pid, needle, limit=8, ctx=160):
    h = k32.OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, False, pid)
    if not h:
        raise OSError("OpenProcess failed")
    hits = []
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
                        start = 0
                        while True:
                            p = data.find(needle, start)
                            if p < 0:
                                break
                            lo = max(0, p - ctx)
                            hi = min(len(data), p + len(needle) + ctx)
                            hits.append((base + off + p, data[lo:hi]))
                            start = p + 1
                            if len(hits) >= limit:
                                return hits
                    off += chunk
            addr = base + size
    finally:
        k32.CloseHandle(h)
    return hits


if __name__ == "__main__":
    needle = sys.argv[1].encode() if len(sys.argv) > 1 else b"authst"
    name = sys.argv[2] if len(sys.argv) > 2 else "QQMusic.exe"
    pids = find_pid(name)
    print("pids:", pids)
    for pid in pids[:1]:
        for a, b in scan_ctx(pid, needle, limit=10):
            print("--- 0x%X" % a)
            print(repr(b))
