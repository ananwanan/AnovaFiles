"""Count handle types in our own isolated Windows x64 Shell query test."""
from collections import Counter
import ctypes as c
from ctypes import wintypes as w
import json
import os
import subprocess

k = c.WinDLL("kernel32")


class Entry(c.Structure):
    # Windows SDK processsnapshot.h PSS_HANDLE_ENTRY, x64.
    _fields_ = [
        ("handle", w.HANDLE), ("flags", w.DWORD), ("type", w.DWORD),
        ("captured", w.FILETIME), ("basic", w.DWORD * 6), ("created", w.FILETIME),
        ("type_bytes", w.WORD), ("type_name", w.HANDLE),
        ("name_bytes", w.WORD), ("name", w.HANDLE), ("specific", c.c_byte * 48)
    ]


def check(code):
    if code:
        raise c.WinError(code)


def snapshot(process):
    snap, marker = w.HANDLE(), w.HANDLE()
    # HANDLES, HANDLE_NAME_INFORMATION and HANDLE_BASIC_INFORMATION.
    # Only type totals are recorded. Never read or print object names.
    handle = w.HANDLE(int(process._handle))
    check(k.PssCaptureSnapshot(handle, 0x1c, 0, c.byref(snap)))
    try:
        check(k.PssWalkMarkerCreate(None, c.byref(marker)))
        row = Entry()
        counts = Counter()
        while True:
            code = k.PssWalkSnapshot(snap, 2, marker, c.byref(row), c.sizeof(row))
            if code == 259:  # ERROR_NO_MORE_ITEMS
                return counts
            check(code)
            kind = (c.wstring_at(row.type_name, row.type_bytes // 2).rstrip("\0")
                    if row.type_name else "Unknown")
            counts[kind] += 1
    finally:
        if marker:
            k.PssWalkMarkerFree(marker)
        k.PssFreeSnapshot(handle, snap)


if __name__ == "__main__":
    assert c.sizeof(w.HANDLE) == 8
    build = subprocess.run(
        ["cargo", "test", "-p", "anova-fs", "--locked", "--lib", "--no-run",
         "--message-format=json"], check=True, stdout=subprocess.PIPE)
    binary = next(row["executable"] for row in map(json.loads, build.stdout.splitlines())
                  if row.get("executable") and row["target"]["name"] == "anova_fs")
    env = dict(os.environ, ANOVA_SHELL_LONG_IDLE="1")
    env.pop("ANOVA_SHELL_PROBE_CLSID", None)
    args = [binary, "shell_provider_resources", "--ignored", "--nocapture", "--test-threads=1"]
    samples = 0
    with subprocess.Popen(args, stdout=subprocess.PIPE, text=True,
                          env=env, creationflags=subprocess.CREATE_NO_WINDOW) as child:
        for line in child.stdout:
            if "query=true" in line or "IDLE provider" in line:
                # The last idle message is immediately followed by process teardown.
                if "seconds=180 " in line:
                    print(line.strip())
                    continue
                counts = snapshot(child)
                print(line.strip(), "ALPC", counts["ALPC Port"],
                      "unclassified", counts["Unknown"], flush=True)
                samples += 1
        assert child.wait() == 0 and samples == 39
