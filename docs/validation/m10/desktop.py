"""Attended native keyboard, modal containment and cross-process UIA validation."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import random
import subprocess
import tempfile
import threading
from queue import Queue
import time

from PIL import ImageGrab

from native import launch, profile, wait, u


def check(app, folder, data, out, light, cycles, seed, language):
    dpi = app.dpi
    key = app.keys
    app.activate()
    time.sleep(.7)
    base = f"{dpi}-{'light' if light else 'dark'}"
    print(base, language, "startup HWND ms", round(app.start_ms, 1), flush=True)
    zh = language == "zh-CN"
    selected, unselected = ("已选中", "未选中") if zh else ("Selected", "Not selected")
    address, rename = ("地址", "重命名") if zh else ("Address", "Rename")
    recycle = "移至回收站" if zh else "Move to Recycle Bin"
    client = subprocess.Popen(["pwsh", "-NoProfile", "-File", Path(__file__).with_name("inspect.ps1"),
                               str(app.hwnd)], text=True, encoding="utf-8", stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, creationflags=subprocess.CREATE_NO_WINDOW)
    replies = Queue()
    def reader():
        for line in client.stdout:
            replies.put(line)
    threading.Thread(target=reader, daemon=True).start()

    def snapshot(name):
        assert app.foreground()
        box = w.RECT()
        p = w.POINT()
        u.GetClientRect(app.hwnd, c.byref(box))
        u.ClientToScreen(app.hwnd, c.byref(p))
        image = ImageGrab.grab((p.x, p.y, p.x+box.right, p.y+box.bottom), all_screens=True)
        assert len(image.resize((240, 120)).getcolors(30000)) > 40
        image.save(out / f"{base}-{name}.png")

    def query():
        client.stdin.write("read\n")
        client.stdin.flush()
        rows = json.loads(replies.get(timeout=15))
        if not rows:
            raise RuntimeError("UIA returned no client controls")
        return rows

    def focus(role, text=""):
        rows = query()
        current = [r for r in rows if r["focused"]]
        assert len(current) == 1 and current[0]["enabled"], rows
        item = current[0]
        if role == "List" and item["role"] == "ControlType.ListItem":
            owner, = [r for r in rows if r["id"] == "AnovaRegion3"]
            assert item["name"] in owner["name"] and item["status"] in (selected, unselected)
            assert 1 <= sum(r["role"] == "ControlType.ListItem" for r in rows) <= 17
            item = owner
        assert item["role"] == "ControlType." + role and text in item["name"], rows
        return item

    try:
        # Wait for the out-of-process client and any Settings transition before
        # sending keys. Every subsequent keystroke still checks foreground ownership.
        query()
        app.activate()
        key(117)
        wait(lambda: ("80 个项目" if zh else "80 items") in focus("List")["status"])
        snapshot("normal")
        key(36)
        assert focus("ListItem", "000")["status"] == selected
        focus("List", "000")
        key(35)
        assert focus("ListItem", "079")["status"] == selected
        focus("List", "079")
        key(33)
        assert "079" not in focus("List")["name"]
        key(34)
        focus("List", "079")
        key(38)
        focus("List", "078")
        key(40)
        focus("List", "079")
        key(16, 36)
        assert ("已选中 80 项" if zh else "80 selected") in focus("List")["status"]
        key(27)
        key(9)
        assert str(folder) in focus("Edit", address)["status"]
        key(9)
        focus("Edit", "筛选" if zh else "Filter")
        key(16, 9)
        focus("Edit", address)
        key(16, 9)
        focus("List")
        key(36)
        key(113)
        focus("Pane", rename)
        key(9)
        assert focus("Pane", rename)["status"].startswith("保存。" if zh else "Save.")
        assert len(query()) == 1
        snapshot("modal")
        key(16, 9)
        key(27)
        focus("List", "000")
        key(46)
        focus("Pane", recycle)
        key(9)
        assert focus("Pane", recycle)["status"].startswith("取消。" if zh else "Cancel.")
        key(13)
        focus("List", "000")
        assert len(list(folder.iterdir())) == 80
        key(32, delay=.55)
        focus("Document")
        key(27)
        focus("List")
        key(17, 16, 70)
        focus("Edit", "文件名" if zh else "Filename")
        key(9)
        focus("Edit", "搜索根目录" if zh else "Search root")
        key(117)
        key(17, 16, 83, delay=.55)
        focus("List", "右侧文件" if zh else "Right files")
        key(17, 117)
        focus("List", "左侧文件" if zh else "Left files")
        u.ShowWindow(app.hwnd, 3)
        time.sleep(.55)
        snapshot("maximized")
        key(17, 16, 83)
        u.ShowWindow(app.hwnd, 9)
        assert u.SetWindowPos(app.hwnd, 0, 15, 15, round(812*dpi/96), round(540*dpi/96), 4)
        time.sleep(.6)
        snapshot("compact")
        key(17, 74)
        recovery, = [r for r in query() if r["id"] == "AnovaRegion5"]
        assert recovery["name"] == ("任务与恢复" if zh else "Tasks and recovery")
        assert ("1 条恢复记录" if zh else "1 recovery") in recovery["status"]
        snapshot("recovery")
        key(18, 16, 82)
        key(18, 16, 82, delay=.5)
        wait(lambda: json.loads((data / "recovery.json").read_text())["pending"] == [])
        key(17, 74)
        key(117)
        focus("List")
        print("PASS focus, containment, recovery, 3 sizes", app.resources(), flush=True)
        if cycles:
            print("lifecycle seed", seed, "rounds", cycles, flush=True)
            rng = random.Random(seed)
            u.ShowWindow(app.hwnd, 3)
            time.sleep(.7)
            if any(r["name"] == "Filename" for r in query()):
                bounds = w.RECT()
                assert u.GetClientRect(app.hwnd, c.byref(bounds))
                app.click(round(bounds.right * 96 / dpi) - 35, 64)
                time.sleep(.4)
            assert not any(r["name"] == "Filename" for r in query())
            actions = ["tabs", "split", "theme", "password", "tools", "batch"]
            for i in range(cycles):
                rng.shuffle(actions)
                for action in actions:
                    key(117)
                    focus("List")
                    if action == "tabs":
                        key(17, 84, delay=.5)
                        key(17, 9)
                        key(17, 16, 9)
                        key(17, 87, delay=.5)
                    elif action == "split":
                        key(17, 16, 83, delay=.55)
                        focus("List", "Right files")
                        key(17, 117)
                        focus("List", "Left files")
                        key(17, 16, 83, delay=.55)
                    elif action == "theme":
                        key(17, 16, 84, delay=.5)
                    elif action == "password":
                        key(35)
                        focus("List", "079-locked.7z")
                        key(13, delay=.7)
                        wait(lambda: any("Unlock archive" in r["name"] for r in query()))
                        key(55)
                        key(51)
                        assert "73" not in str(query())
                        assert "masked" in focus("Pane", "Unlock archive")["status"]
                        if not i:
                            snapshot("unlock")
                        key(27, delay=.45)
                    else:
                        key(36)
                        focus("List", "000")
                        if action == "tools":
                            app.click(508, 116)
                            time.sleep(.5)
                        else:
                            key(16, 40)
                            key(113, delay=.5)
                        focus("Group", "File tools" if action == "tools" else "Batch rename")
                        key(9)
                        key(16, 9)
                        if not i:
                            snapshot(action)
                        key(27, delay=.45)
                    focus("List")
                print("cycle", i + 1, actions, app.resources(), flush=True)
    except BaseException:
        if app.foreground():
            snapshot("failure")
        raise
    finally:
        client.stdin.close()
        try:
            client.wait(timeout=5)
        except subprocess.TimeoutExpired:
            client.kill()
            client.wait()


def trial(out, light, dpi, cycles, archive, seed, language):
    with tempfile.TemporaryDirectory(prefix="anova-access-") as tmp:
        root = Path(tmp)
        folder, data = root / "Documents", root / "Settings"
        folder.mkdir()
        for i in range(79 if cycles else 80):
            (folder / (f"{i:03}-資料-" + "long-name-"*9 + ".txt")).write_bytes(str(i).encode())
        if cycles:
            (folder / "079-locked.7z").write_bytes(archive.read_bytes())
        before = {p.name:p.read_bytes() for p in folder.iterdir()}
        profile(data, [folder], light)
        pending = dict(id=1, started=1798390000, action="Rename", source=[68,58,92,97],
                       target=[68,58,92,98], artifact=None)
        (data / "recovery.json").write_text(json.dumps(dict(version=1,next=2,pending=[pending])))
        with launch(root, data, language=language) as app:
            if dpi is not None:
                assert app.dpi == dpi, (app.dpi, dpi)
            check(app, folder, data, out, light, cycles, seed, language)
        assert before == {p.name:p.read_bytes() for p in folder.iterdir()}
        if cycles:
            saved = json.loads((data / "session.json").read_text())
            assert len(saved["tabs"]) == len(saved["tabs"][0]["panes"]) == 1
            assert saved["light"] == (light ^ bool(cycles % 2))
            print("PASS session, theme, contents, password cancellation and close", flush=True)
    assert not root.exists()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, default=Path("target/m10-desktop"))
    parser.add_argument("--light", action="store_true")
    parser.add_argument("--language", choices=("en", "zh-CN"), default="en")
    parser.add_argument("--dpi", type=int)
    parser.add_argument("--cycles", type=int, default=0)
    parser.add_argument("--archive", type=Path, help="Header-encrypted test 7z for lifecycle rounds")
    parser.add_argument("--seed", type=int, default=102027)
    args = parser.parse_args()
    if not 0 <= args.cycles <= 256 or (args.cycles and not args.archive):
        parser.error("Use 0-256 cycles and provide --archive for nonzero cycles")
    if args.cycles and args.language != "en":
        parser.error("The optional lifecycle rounds use English toolbar coordinates")
    args.out.mkdir(parents=True, exist_ok=True)
    trial(args.out, args.light, args.dpi, args.cycles, args.archive, args.seed, args.language)
