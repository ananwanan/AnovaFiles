"""Exercise encrypted 7z unlock and extraction from each pane on Windows."""
import ctypes as c
from ctypes import wintypes as w
from pathlib import Path
import json
import os
import secrets
import subprocess
import tempfile
import time

import py7zr

u = c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
u.GetForegroundWindow.restype = w.HWND


def pane(path):
    return dict(paths=[list(map(ord, str(path)))], cursor=0, column=0,
                descending=False, hidden=False, query="")


def run(side):
    with tempfile.TemporaryDirectory(prefix="anova-split-") as temp:
        data = Path(temp)
        folders = [data / "left", data / "right"]
        for folder in folders:
            folder.mkdir()
        src = folders[side] / "sample.7z"
        destination = folders[1 - side]
        payload = secrets.token_bytes(96)
        secret = "".join(secrets.choice("123456789") for _ in range(15))
        with py7zr.SevenZipFile(src, "w", password=secret, header_encryption=True) as stream:
            stream.writestr(payload, "verified.bin")
        tabs = [dict(side=side, ratio=.5, panes=list(map(pane, folders)))]
        (data / "session.json").write_text(json.dumps(
            dict(version=1, light=bool(side), active=0, tabs=tabs)))
        app = subprocess.Popen(["target/release/anova-app.exe"],
                               env=dict(os.environ, ANOVA_DATA_DIR=temp),
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

        def mine(hwnd):
            pid = w.DWORD()
            u.GetWindowThreadProcessId(hwnd, c.byref(pid))
            return pid.value == app.pid

        windows = []

        @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def collect(hwnd, _):
            if mine(hwnd) and u.IsWindowVisible(hwnd):
                windows.append(hwnd)
            return True

        def keys(*codes):
            assert u.GetForegroundWindow() == hwnd and mine(hwnd)
            for code in codes:
                u.keybd_event(code, 0, 0, 0)
            for code in reversed(codes):
                u.keybd_event(code, 0, 2, 0)
            time.sleep(.3)

        def enter(text):
            assert u.GetForegroundWindow() == hwnd and mine(hwnd)
            for char in text:
                u.SendMessageW(hwnd, 0x102, ord(char), 1)
            time.sleep(.3)
            keys(13)
            time.sleep(1.5)

        try:
            for _ in range(60):
                time.sleep(.25)
                u.EnumWindows(collect, 0)
                if windows:
                    break
            hwnd = windows[0]
            time.sleep(1)
            if u.GetForegroundWindow() != hwnd:
                u.keybd_event(18, 0, 0, 0)
                u.keybd_event(18, 0, 2, 0)
                u.SetForegroundWindow(hwnd)
            time.sleep(1)
            print("side", side, "DPI", u.GetDpiForWindow(hwnd), flush=True)
            keys(117)
            keys(40)
            keys(13)
            time.sleep(1.5)
            enter(secret[:-1])
            keys(17, 65)
            enter(secret)
            if os.environ.get("ANOVA_TEST_EXTRACT") == "selection":
                # Exercise selected extraction when the system owns Ctrl+Alt+E.
                keys(17, 65)
                keys(17, 69)
            else:
                keys(17, 18, 69)
            time.sleep(.5)
            keys(17, 65)
            enter(str(destination))
            output = destination / "verified.bin"
            for _ in range(60):
                if output.is_file():
                    break
                time.sleep(.2)
            assert output.is_file() and output.read_bytes() == payload
            assert sorted(folders[side].iterdir()) == [src]
            assert sorted(destination.iterdir()) == [output]
            u.PostMessageW(hwnd, 16, 0, 0)
            assert app.wait(timeout=12) == 0
            for name in ("tasks.json", "session.json"):
                assert secret not in (data / name).read_text(encoding="utf8")
            print("PASS unlock after incorrect input, opposite folder bytes, profile and exit")
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=8)


for active in (0, 1):
    run(active)
