"""Interrupt only the Release processes and fixtures created by this script."""
import ctypes as c
from ctypes import wintypes as w
from contextlib import closing, contextmanager
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time

import py7zr

u = c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
u.GetForegroundWindow.restype = w.HWND


def until(test, seconds=30):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        result = test()
        if result:
            return result
        time.sleep(.01)
    raise TimeoutError("Expected fixture state did not arrive")


def profile(folder, second=None):
    def tab(path):
        pane = dict(paths=[list(map(ord, str(path)))], cursor=0, column=0,
                    descending=False, hidden=False, query="")
        return dict(side=0, ratio=.5, panes=[pane])

    settings = folder.parent / "settings"
    settings.mkdir()
    tabs = [tab(folder)]
    if second:
        tabs.append(tab(second))
    (settings / "session.json").write_text(json.dumps(
        dict(version=1, light=False, active=0, tabs=tabs)))
    return settings


@contextmanager
def launch(data):
    proc = subprocess.Popen(["target/release/anova-app.exe"],
                            env=dict(os.environ, ANOVA_DATA_DIR=str(data), ANOVA_LANG="en"),
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def mine(hwnd):
        pid = w.DWORD()
        u.GetWindowThreadProcessId(hwnd, c.byref(pid))
        return pid.value == proc.pid

    windows = []

    @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def collect(hwnd, _):
        if mine(hwnd) and u.IsWindowVisible(hwnd):
            windows.append(hwnd)
        return True

    def key(*codes, delay=.25):
        assert proc.poll() is None and u.GetForegroundWindow() == hwnd and mine(hwnd)
        for code in codes:
            u.keybd_event(code, 0, 0, 0)
        for code in reversed(codes):
            u.keybd_event(code, 0, 2, 0)
        time.sleep(delay)

    try:
        until(lambda: u.EnumWindows(collect, 0) and windows)
        hwnd = windows[0]
        time.sleep(1.5)
        if u.GetForegroundWindow() != hwnd:
            u.keybd_event(18, 0, 0, 0)
            u.keybd_event(18, 0, 2, 0)
            u.SetForegroundWindow(hwnd)
        time.sleep(.5)
        yield proc, hwnd, key
        if proc.poll() is None:
            u.PostMessageW(hwnd, 16, 0, 0)
            assert proc.wait(timeout=15) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=10)


def interrupt_index(work):
    folder = work / "search"
    tree = folder / "nested"
    tree.mkdir(parents=True)
    data = profile(folder)
    for i in range(6000):
        (tree / f"item-{i}.txt").touch()
    db = data / "Index/files.db"

    def state():
        if db.is_file():
            try:
                with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True, timeout=.025)) as con:
                    return con.execute("SELECT state,files,(SELECT count(*) FROM entries) FROM roots").fetchone()
            except sqlite3.OperationalError:
                pass
        return None

    with launch(data) as (proc, hwnd, keys):
        dpi = u.GetDpiForWindow(hwnd)
        rect = w.RECT()
        u.GetClientRect(hwnd, c.byref(rect))

        def click(right, y):
            pos = rect.right - round(right*dpi/96) + (round(y*dpi/96) << 16)
            for msg, flags in [(512, 0), (513, 1), (514, 0)]:
                u.SendMessageW(hwnd, msg, flags, pos)

        keys(17, 16, 70, delay=.6)
        click(195, 128)
        time.sleep(.55)
        click(155, 163)
        until(lambda: (row := state()) and row[0] == "scanning" and row[2] >= 512)
        proc.kill()
        proc.wait(timeout=10)
        old = state()
        assert old[0] == "scanning" and old[1] == 0, old
        print("Interrupted initial scan", old, flush=True)
    (tree / "offline.txt").write_bytes(b"preserve")
    with launch(data):
        until(lambda: state() == ("ready", 6001, 6002))
        assert (tree / "offline.txt").read_bytes() == b"preserve"
        print("Restart and unpublished generation cleanup", state(), flush=True)


def extract(work, packed, interrupt):
    src = work / "source"
    src.mkdir(parents=True)
    other = work / "unrelated"
    other.mkdir()
    marker = other / "keep.txt"
    marker.write_bytes(b"sentinel")
    data = profile(src, other)
    archive = src / "case.7z"
    os.link(packed, archive)
    expected = src / "case.7z.extracted" / "large.bin"
    with launch(data) as (proc, hwnd, keys):
        keys(117)
        keys(40)
        keys(13, delay=1.2)
        if os.environ.get("ANOVA_TEST_EXTRACT") == "toolbar":
            # Use the same Extract all action when Ctrl+Alt+E is registered globally.
            assert proc.poll() is None and u.GetForegroundWindow() == hwnd
            dpi = u.GetDpiForWindow(hwnd)
            pos = round(470*dpi/96) + (round(64*dpi/96) << 16)
            for msg, flags in [(512, 0), (513, 1), (514, 0)]:
                u.SendMessageW(hwnd, msg, flags, pos)
            time.sleep(.6)
        else:
            keys(17, 18, 69, delay=.6)
        keys(13, delay=0)
        until(lambda: list(expected.parent.glob(".anova-*.tmp")))
        if interrupt:
            proc.kill()
            proc.wait(timeout=10)
            assert not expected.exists()
            print("Stopped during extraction staging", flush=True)
        else:
            keys(17, 87)
            until(expected.is_file)
            assert expected.stat().st_size == 256 << 20
            with expected.open("rb") as contents:
                for _ in range(256):
                    assert contents.read(1 << 20) == bytes(1 << 20)
            assert not list(expected.parent.glob(".anova-*.tmp"))
    if interrupt:
        stages = {p: p.stat().st_size for p in expected.parent.glob(".anova-*.tmp")}
        assert len(stages) == 1
        with launch(data):
            assert not expected.exists()
            assert all(p.stat().st_size == size for p, size in stages.items())
        print("Restart preserved one incomplete stage without publishing or retrying")
    else:
        session = json.loads((data / "session.json").read_text(encoding="utf8"))
        assert len(session["tabs"]) == 1
        print("Closing the originating tab preserved the job and verified 256 MiB")
    assert marker.read_bytes() == b"sentinel"
    assert sorted(other.iterdir()) == [marker]


with tempfile.TemporaryDirectory(prefix="anova-restart-") as tmp:
    root = Path(tmp)
    interrupt_index(root / "index")
    raw = root / "large.bin"
    with raw.open("wb") as f:
        f.truncate(256 << 20)
    packed = root / "input.7z"
    with py7zr.SevenZipFile(packed, "w", filters=[{"id": py7zr.FILTER_COPY}]) as z:
        z.write(raw, raw.name)
    extract(root / "interrupted", packed, True)
    extract(root / "closed", packed, False)
print("PASS all test-owned fixtures and cleanup")
