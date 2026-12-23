"""Sample only our child running the opt-in two-burst Shell query test on Windows x64."""
import ctypes as c
from ctypes import wintypes as w
import json
import os
import subprocess
import time

from handles import check, k, snapshot


class Thread(c.Structure):
    # Windows SDK processsnapshot.h PSS_THREAD_ENTRY. No thread contexts requested.
    _fields_ = [
        ("status", w.DWORD), ("teb", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD),
        ("affinity", c.c_size_t), ("priority", c.c_int), ("base_priority", c.c_int),
        ("arg", w.HANDLE), ("syscall", w.WORD), ("times", w.FILETIME * 4),
        ("start", w.HANDLE), ("capture", w.FILETIME), ("flags", w.DWORD),
        ("suspend", w.WORD), ("size", w.WORD), ("context", w.HANDLE),
    ]


class Module(c.Structure):
    _fields_ = [("base", w.HANDLE), ("size", w.DWORD), ("entry", w.HANDLE)]


def threads(child):
    handle = w.HANDLE(int(child._handle))
    modules, needed = (w.HMODULE * 1024)(), w.DWORD()
    if not k.K32EnumProcessModules(handle, modules, c.sizeof(modules), c.byref(needed)):
        raise c.WinError()
    if needed.value > c.sizeof(modules):
        raise RuntimeError("Module list truncated")
    work = range(0)
    name = c.create_unicode_buffer(260)
    for address in modules[:needed.value // c.sizeof(w.HMODULE)]:
        module = w.HMODULE(address)
        if not k.K32GetModuleBaseNameW(handle, module, name, len(name)):
            raise c.WinError()
        if name.value.lower() == "workfoldersshell.dll":
            m = Module()
            if not k.K32GetModuleInformation(handle, module, c.byref(m), c.sizeof(m)):
                raise c.WinError()
            work = range(m.base, m.base + m.size)
            break
    snap, marker = w.HANDLE(), w.HANDLE()
    check(k.PssCaptureSnapshot(handle, 0x80, 0, c.byref(snap)))  # PSS_CAPTURE_THREADS
    try:
        check(k.PssWalkMarkerCreate(None, c.byref(marker)))
        row = Thread()
        total = starts = 0
        while True:
            code = k.PssWalkSnapshot(snap, 3, marker, c.byref(row), c.sizeof(row))
            if code == 259:
                return total, starts
            check(code)
            if row.pid != child.pid:
                raise RuntimeError("Unexpected process in thread snapshot")
            if not row.flags & 1:
                total += 1
                starts += row.start in work
    finally:
        if marker:
            k.PssWalkMarkerFree(marker)
        k.PssFreeSnapshot(handle, snap)


def measure(binary):
    env = dict(os.environ, ANOVA_SHELL_BURSTS="1")
    env.pop("ANOVA_SHELL_PROBE_CLSID", None)
    args = [binary, "shell_provider_resources", "--ignored", "--nocapture", "--test-threads=1"]
    start = time.monotonic()
    samples = 0
    with subprocess.Popen(args, stdout=subprocess.PIPE, text=True,
                          env=env, creationflags=subprocess.CREATE_NO_WINDOW) as child:
        try:
            for line in child.stdout:
                if "BIND " not in line and "IDLE provider" not in line:
                    print(line.strip(), flush=True)
                    continue
                if "seconds=720 " in line:  # Last message precedes immediate teardown.
                    print(line.strip(), flush=True)
                    continue
                if "seconds=" in line and int(line.split("seconds=")[1].split()[0]) % 30 and "seconds=715 " not in line:
                    continue
                counts = snapshot(child)
                total, work = threads(child)
                print(round(time.monotonic() - start, 1), line.strip().split(" ... ")[-1],
                      "ALPC", counts["ALPC Port"], "threads", total, "WorkFolders", work,
                      flush=True)
                samples += 1
            if child.wait(timeout=10) or samples != 39:
                raise RuntimeError(f"Incomplete Shell run ({samples} samples)")
        finally:
            if child.poll() is None:
                child.terminate()


if __name__ == "__main__":
    if c.sizeof(w.HANDLE) != 8 or c.sizeof(Thread) != 120:
        raise RuntimeError("Requires x64 Windows Python")
    build = subprocess.run(
        ["cargo", "test", "-p", "anova-fs", "--release", "--locked", "--lib", "--no-run",
         "--message-format=json"], check=True, stdout=subprocess.PIPE)
    measure(next(row["executable"] for row in map(json.loads, build.stdout.splitlines())
                 if row.get("executable") and row["target"]["name"] == "anova_fs"))
