# -*- coding: utf-8 -*-
"""dump 指定地址附近的内存 (只读)"""
import ctypes
import sys

sys.path.insert(0, r"D:\pythonspider\youzi-new\qq_music\tools")
from dump_authst import (k32, find_pid, PROCESS_QUERY_INFORMATION,
                         PROCESS_VM_READ)

if __name__ == "__main__":
    addr = int(sys.argv[1], 16)
    length = int(sys.argv[2]) if len(sys.argv) > 2 else 4096
    pid = find_pid("QQMusic.exe")[0]
    h = k32.OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, False, pid)
    buf = ctypes.create_string_buffer(length)
    read = ctypes.c_size_t(0)
    ok = k32.ReadProcessMemory(h, ctypes.c_void_p(addr), buf, length, ctypes.byref(read))
    k32.CloseHandle(h)
    if not ok:
        print("read failed, err=%d" % ctypes.get_last_error())
        sys.exit(1)
    data = buf.raw[:read.value]
    sys.stdout.buffer.write(data)
