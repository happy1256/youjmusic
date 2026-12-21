# -*- coding: utf-8 -*-
"""
从运行中的 QQMusic.exe 进程内存提取 API 凭据 (uin + authst)

原理:
  Windows 版 QQ 音乐不把 authst 落盘, 只在登录后存于进程内存的 JSON 里
  (形如 {"uin":"2133261055","authst":"<base64url>",...})
  所以用 Win32 的 OpenProcess + VirtualQueryEx + ReadProcessMemory 扫内存。

用法: python dump_authst.py [进程名]
"""
import ctypes
import ctypes.wintypes as wt
import json
import re
import sys

k32 = ctypes.WinDLL("kernel32", use_last_error=True)

PROCESS_QUERY_INFORMATION = 0x0400
PROCESS_VM_READ = 0x0010

MEM_COMMIT = 0x1000
PAGE_NOACCESS = 0x01
PAGE_GUARD = 0x100
READABLE = {0x02, 0x04, 0x20, 0x40, 0x80}  # READONLY / READWRITE / EXECUTE_READ / EXECUTE_READWRITE / WRITECOPY


class MEMORY_BASIC_INFORMATION64(ctypes.Structure):
    _fields_ = [
        ("BaseAddress", ctypes.c_ulonglong),
        ("AllocationBase", ctypes.c_ulonglong),
        ("AllocationProtect", wt.DWORD),
        ("PartitionId", wt.WORD),
        ("__alignment1", wt.WORD),
        ("RegionSize", ctypes.c_ulonglong),
        ("State", wt.DWORD),
        ("Protect", wt.DWORD),
        ("Type", wt.DWORD),
        ("__alignment2", wt.DWORD),
    ]


k32.OpenProcess.restype = wt.HANDLE
k32.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
k32.VirtualQueryEx.restype = ctypes.c_size_t
k32.VirtualQueryEx.argtypes = [wt.HANDLE, ctypes.c_void_p,
                               ctypes.POINTER(MEMORY_BASIC_INFORMATION64), ctypes.c_size_t]
k32.ReadProcessMemory.restype = wt.BOOL
k32.ReadProcessMemory.argtypes = [wt.HANDLE, ctypes.c_void_p, ctypes.c_void_p,
                                  ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
k32.CloseHandle.argtypes = [wt.HANDLE]


def find_pid(name):
    """用 CreateToolhelp32Snapshot 枚举进程"""
    TH32CS_SNAPPROCESS = 0x00000002

    class PROCESSENTRY32W(ctypes.Structure):
        _fields_ = [
            ("dwSize", wt.DWORD), ("cntUsage", wt.DWORD),
            ("th32ProcessID", wt.DWORD), ("th32DefaultHeapID", ctypes.POINTER(ctypes.c_ulong)),
            ("th32ModuleID", wt.DWORD), ("cntThreads", wt.DWORD),
            ("th32ParentProcessID", wt.DWORD), ("pcPriClassBase", ctypes.c_long),
            ("dwFlags", wt.DWORD), ("szExeFile", wt.WCHAR * 260),
        ]

    k32.CreateToolhelp32Snapshot.restype = wt.HANDLE
    k32.CreateToolhelp32Snapshot.argtypes = [wt.DWORD, wt.DWORD]
    k32.Process32FirstW.argtypes = [wt.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]
    k32.Process32NextW.argtypes = [wt.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]

    snap = k32.CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
    if snap == wt.HANDLE(-1).value:
        raise OSError("CreateToolhelp32Snapshot failed")
    pe = PROCESSENTRY32W()
    pe.dwSize = ctypes.sizeof(pe)
    hits = []
    ok = k32.Process32FirstW(snap, ctypes.byref(pe))
    while ok:
        if pe.szExeFile.lower() == name.lower():
            hits.append(pe.th32ProcessID)
        ok = k32.Process32NextW(snap, ctypes.byref(pe))
    k32.CloseHandle(snap)
    return hits


def scan(pid, needles):
    """扫描进程内存, 返回 {needle: 找到的值}"""
    h = k32.OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, False, pid)
    if not h:
        raise OSError("OpenProcess(%d) failed: %s" % (pid, ctypes.get_last_error()))

    found = {}
    addr = 0
    mbi = MEMORY_BASIC_INFORMATION64()
    buf = ctypes.create_string_buffer(1 << 20)  # 1MB
    read = ctypes.c_size_t(0)
    total = 0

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
                    if k32.ReadProcessMemory(h, ctypes.c_void_p(base + off),
                                             buf, chunk, ctypes.byref(read)):
                        total += read.value
                        data = buf.raw[:read.value]
                        for key in needles:
                            if key in found:
                                continue
                            pos = data.find(key)
                            if pos >= 0:
                                tail = data[pos + len(key):pos + len(key) + 4096]
                                m = re.match(rb'[\x20-\x7e]{8,}', tail)
                                if m:
                                    found[key] = m.group().decode()
                    off += chunk
            addr = base + size
    finally:
        k32.CloseHandle(h)

    return found, total


def main():
    name = sys.argv[1] if len(sys.argv) > 1 else "QQMusic.exe"
    pids = find_pid(name)
    if not pids:
        print(json.dumps({"error": "%s not running" % name}, ensure_ascii=False))
        return 1
    pid = pids[0]
    needles = [b'"authst":"', b'"uin":"', b'"ekey":"', b'"musicid":"']
    found, scanned = scan(pid, needles)
    out = {"pid": pid, "scanned_mb": round(scanned / 1048576, 1)}
    for k, v in found.items():
        out[k.decode().strip('"').rstrip(':')] = v
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
