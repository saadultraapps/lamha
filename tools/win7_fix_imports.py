#!/usr/bin/env python3
"""After building for Windows 7: one library used by Lamha imports CoTaskMemFree from combase.dll,
which Windows 7 does not have. ole32.dll has the same function on every Windows version,
so the import's library name is changed to ole32.dll. Usage: win7_fix_imports.py Lamha.exe"""
import sys
p = sys.argv[1]
data = bytearray(open(p, "rb").read())
old, new = b"combase.dll\x00", b"ole32.dll\x00\x00\x00"
n = data.count(old)
if n == 0:
    print("no combase.dll import, nothing to change")
    sys.exit(0)
if n != 1:
    sys.exit(f"expected one combase.dll name, found {n}")
data = data.replace(old, new)
open(p, "wb").write(data)
print("combase.dll import now comes from ole32.dll")
