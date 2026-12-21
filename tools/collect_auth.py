# -*- coding: utf-8 -*-
"""
收集 QQMusic.exe 内存里所有 authst / uin 候选并去重
authst 有多种出现形态: <authst>hex</authst> / "authst":"..." / authst=...
"""
import ctypes
import re
import sys

sys.path.insert(0, r"D:\pythonspider\youzi-new\qq_music\tools")
from dump_authst import (k32, find_pid, MEMORY_BASIC_INFORMATION64,
                         PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
                         MEM_COMMIT, PAGE_GUARD, READABLE)

PATTERNS = [
    re.compile(rb"<authst>([0-9A-Za-z+/=_\-]{16,})</authst>"),
    re.compile(rb'"authst"\s*:\s*"([0-9A-Za-z+/=_\-]{16,})"'),
    re.compile(rb'authst=([0-9A-Za-z+/=_\-]{16,})'),
    re.compile(rb'"authst":"([0-9A-Za-z+/=_\-]{16,})"'),
]
UIN_PATTERNS = [
    re.compile(rb"<qq>(\d{5,12})</qq>"),
    re.compile(rb'"uin"\s*:\s*"?(\d{5,12})"?'),
    re.compile(rb"uin=(\d{5,12})"),
]


def main():
    pid = find_pid("QQMusic.exe")[0]
    h = k32.OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, False, pid)
    auth = {}
    uins = {}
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
                        for p in PATTERNS:
                            for m in p.finditer(data):
                                v = m.group(1)
                                if len(v) >= 64:
                                    auth[v] = auth.get(v, 0) + 1
                        for p in UIN_PATTERNS:
                            for m in p.finditer(data):
                                v = m.group(1)
                                uins[v] = uins.get(v, 0) + 1
                    off += chunk
            addr = base + size
    finally:
        k32.CloseHandle(h)

    print("=== authst 候选 (按出现次数) ===")
    for v, c in sorted(auth.items(), key=lambda x: -x[1]):
        print("  %3dx len=%3d %s" % (c, len(v), v.decode('latin1')))
    print("\n=== uin 候选 ===")
    for v, c in sorted(uins.items(), key=lambda x: -x[1]):
        print("  %3dx %s" % (c, v.decode()))


if __name__ == "__main__":
    main()
