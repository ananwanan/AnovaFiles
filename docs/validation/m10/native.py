"""Private-profile Release trials. Never inject global input from a soak."""
from contextlib import contextmanager
import ctypes as c
from ctypes import wintypes as w
import json
import math
import os
from pathlib import Path
import subprocess
import time

import psutil

u = c.WinDLL("user32", use_last_error=True)
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
u.GetForegroundWindow.restype = w.HWND
u.SendMessageTimeoutW.argtypes = (w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT,
                                 w.UINT, c.POINTER(c.c_size_t))
u.GetGuiResources.argtypes = (w.HANDLE, w.DWORD)
kernel = c.windll.kernel32
kernel.OpenProcess.restype = w.HANDLE
kernel.CloseHandle.argtypes = (w.HANDLE,)


def pct(values):
    xs = sorted(values)
    return [round(xs[math.ceil(len(xs) * q / 100) - 1], 3) for q in (50, 95, 99)]


def wait(test, timeout=15):
    limit = time.monotonic() + timeout
    while time.monotonic() < limit:
        if value := test():
            return value
        time.sleep(.01)
    raise TimeoutError(test)


def owner(hwnd):
    pid = w.DWORD()
    u.GetWindowThreadProcessId(hwnd, c.byref(pid))
    return pid.value


def profile(data, folders, light=False, preview=False):
    data.mkdir(exist_ok=True)
    tabs = []
    for folder in folders:
        units = list(memoryview(str(folder).encode("utf-16-le")).cast("H"))
        pane = dict(paths=[units], cursor=0, column=0, descending=False, hidden=False, query="")
        tabs.append(dict(side=0, ratio=.5, panes=[pane]))
    (data / "session.json").write_text(json.dumps(dict(
        version=1, light=light, preview=preview, active=0, tabs=tabs)), encoding="utf-8")


class Window:
    def __init__(self, child):
        self.child = child
        self.process = psutil.Process(child.pid)
        self.hwnd = None

        @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def collect(hwnd, unused):
            if owner(hwnd) == child.pid and u.IsWindowVisible(hwnd):
                text = c.create_unicode_buffer(512)
                u.GetClassNameW(hwnd, text, len(text))
                if text.value == "Zed::Window":
                    self.hwnd = hwnd
                    return False
            return True

        def ready():
            if child.poll() is not None:
                raise RuntimeError(f"Startup failed, exit {child.returncode}")
            u.EnumWindows(collect, 0)
            return self.hwnd
        wait(ready, 60)

    def send(self, message=0, flags=0, param=0):
        if self.child.poll() is not None or owner(self.hwnd) != self.child.pid:
            raise RuntimeError("Lost the test window")
        result = c.c_size_t()
        start = time.monotonic()
        if not u.SendMessageTimeoutW(self.hwnd, message, flags, param, 2, 5000, c.byref(result)):
            error = c.get_last_error()
            seconds = time.monotonic() - start
            raise TimeoutError(f"Window hung or lost, message={message}, error={error}, "
                               f"wait_s={seconds:.3f}, dpi={self.dpi}, exit={self.child.poll()}")
        return result.value

    @property
    def dpi(self):
        return u.GetDpiForWindow(self.hwnd)

    def foreground(self):
        return self.child.poll() is None and u.GetForegroundWindow() == self.hwnd

    def activate(self):
        if not self.foreground():
            u.SetForegroundWindow(self.hwnd)
            wait(self.foreground, 4)

    def keys(self, *codes, delay=.20):
        # Only for attended desktop validation with verified foreground focus.
        if not self.foreground():
            raise RuntimeError("Foreground changed")
        for code in codes:
            u.keybd_event(code, 0, 0, 0)
        for code in reversed(codes):
            u.keybd_event(code, 0, 2, 0)
        time.sleep(delay)

    def local_key(self, code):
        self.send(0x100, code, 1)
        self.send(0x101, code, 0xc0000001)

    def click(self, x, y):
        scale = self.dpi / 96
        point = round(x*scale) + (round(y*scale) << 16)
        for message, flags in [(512, 0), (513, 1), (514, 0)]:
            self.send(message, flags, point)
            time.sleep(.03)

    def wheel(self, direction):
        r = w.RECT()
        u.GetClientRect(self.hwnd, c.byref(r))
        p = w.POINT(r.right * 2 // 3, r.bottom * 2 // 3)
        u.ClientToScreen(self.hwnd, c.byref(p))
        self.send(0x20A, (direction * 120 & 65535) << 16, (p.x & 65535) | (p.y << 16))

    def resources(self):
        p = self.process
        m = p.memory_info()
        t = p.cpu_times()
        h = kernel.OpenProcess(0x400, False, p.pid)
        if not h:
            raise OSError("GetGuiResources process access denied")
        try:
            return dict(private=m.private, working=m.wset, peak=m.peak_wset,
                        cpu=round(t.user+t.system, 3), threads=p.num_threads(),
                        handles=p.num_handles(), gdi=u.GetGuiResources(h, 0),
                        user=u.GetGuiResources(h, 1))
        finally:
            kernel.CloseHandle(h)


@contextmanager
def launch(root, data, trace=False, binary="target/release/anova-app.exe", language=None):
    env = dict(os.environ, ANOVA_DATA_DIR=str(data), LOCALAPPDATA=str(root),
               TEMP=str(root), TMP=str(root), ANOVA_TRACE_PAINT=str(int(trace)))
    if language is not None:
        env["ANOVA_LANG"] = language
    log = root / "child.log"
    with log.open("wb") as stream:
        start = time.perf_counter()
        child = subprocess.Popen([binary], env=env, stdout=stream, stderr=stream)
        try:
            window = Window(child)
            window.start_ms = (time.perf_counter()-start)*1000
            yield window
            if child.poll() is None:
                window.send(16)
            if child.wait(timeout=60):
                raise RuntimeError(f"Abnormal exit {child.returncode}")
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=60)
    if b"panicked at" in log.read_bytes():
        raise RuntimeError("Worker panic")
