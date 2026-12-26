"""Give a private STA probe a real GPUI owner. Never register a DLL."""
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from desktop import owner, pane, u, wait


def run(probe, dpi, cycles, light):
    with tempfile.TemporaryDirectory(prefix="anova-provider-") as tmp:
        root = Path(tmp)
        folder = root / "Files"
        folder.mkdir()
        (folder / "keep.txt").write_bytes(b"unchanged")
        tab = dict(side=0, ratio=.5, panes=[pane(folder)])
        (root / "session.json").write_text(json.dumps(
            dict(version=1, light=light, active=0, tabs=[tab])))
        env = dict(os.environ, ANOVA_DATA_DIR=tmp)
        app = subprocess.Popen(["target/release/anova-app.exe"], env=env)
        try:
            def window():
                found = []

                @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
                def inspect(hwnd, _):
                    if owner(hwnd) == app.pid and u.IsWindowVisible(hwnd):
                        found.append(hwnd)
                    return True

                u.EnumWindows(inspect, 0)
                return found[0] if found else None

            hwnd = wait(window, "GPUI owner window")
            time.sleep(.75)
            if u.GetForegroundWindow() != hwnd:
                u.keybd_event(18, 0, 0, 0)
                u.keybd_event(18, 0, 2, 0)
                u.SetForegroundWindow(hwnd)
            wait(lambda: u.GetForegroundWindow() == hwnd, "foreground")
            assert u.GetDpiForWindow(hwnd) == dpi
            print("DPI", dpi, "light" if light else "dark", flush=True)
            args = [probe, "independent_provider", "--ignored", "--nocapture", "--test-threads=1"]
            env.update(ANOVA_TEST_OWNER=str(hwnd), ANOVA_TEST_CYCLES=str(cycles))
            with subprocess.Popen(args, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                  encoding="utf-8", errors="replace") as child:
                try:
                    output = child.communicate(timeout=30 + cycles * 2)[0]
                except subprocess.TimeoutExpired:
                    child.kill()
                    raise
                print(output, flush=True)
                if child.returncode or "1 passed" not in output:
                    raise RuntimeError("Incomplete independent menu test")
            assert u.GetForegroundWindow() == hwnd
            assert (folder / "keep.txt").read_bytes() == b"unchanged"
            u.PostMessageW(hwnd, 16, 0, 0)
            assert app.wait(timeout=10) == 0
            assert json.loads((root / "session.json").read_text())["light"] == light
            print("PASS focus, cancellation, sentinel and clean exit")
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=10)


if __name__ == "__main__":
    for theme in (False, True):
        run(sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), theme)
