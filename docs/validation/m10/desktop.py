"""Attended native keyboard, modal containment and cross-process UIA validation."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import subprocess
import tempfile
import threading
from queue import Queue
import time

from PIL import ImageGrab

from native import launch, profile, wait, u


def check(app, folder, data, out, light):
    dpi = app.dpi
    key = app.keys
    app.activate()
    time.sleep(.7)
    base = f"{dpi}-{'light' if light else 'dark'}"
    print(base, "startup HWND ms", round(app.start_ms, 1), flush=True)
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
        assert item["role"] == "ControlType." + role and text in item["name"], rows
        return item

    try:
        key(117)
        wait(lambda: "80 items" in focus("List")["status"])
        snapshot("normal")
        key(36)
        focus("List", "000")
        key(35)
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
        assert "80 selected" in focus("List")["status"]
        key(27)
        key(9)
        assert str(folder) in focus("Edit", "Address")["status"]
        key(9)
        focus("Edit", "Filter")
        key(16, 9)
        focus("Edit", "Address")
        key(16, 9)
        focus("List")
        key(36)
        key(113)
        focus("Pane", "Rename")
        key(9)
        assert focus("Pane", "Rename")["status"].startswith("Save.")
        assert len(query()) == 1
        snapshot("modal")
        key(16, 9)
        key(27)
        focus("List", "000")
        key(46)
        focus("Pane", "Recycle")
        key(9)
        assert focus("Pane", "Recycle")["status"].startswith("Cancel.")
        key(13)
        focus("List", "000")
        assert len(list(folder.iterdir())) == 80
        key(32, delay=.55)
        focus("Document")
        key(27)
        focus("List")
        key(17, 16, 70)
        focus("Edit", "Filename")
        key(9)
        focus("Edit", "Search root")
        key(117)
        key(17, 16, 83, delay=.55)
        focus("List", "Right files")
        key(17, 117)
        focus("List", "Left files")
        u.ShowWindow(app.hwnd, 3)
        time.sleep(.55)
        snapshot("maximized")
        key(17, 16, 83)
        u.ShowWindow(app.hwnd, 9)
        assert u.SetWindowPos(app.hwnd, 0, 15, 15, round(812*dpi/96), round(540*dpi/96), 4)
        time.sleep(.6)
        snapshot("compact")
        key(17, 74)
        assert any("1 recovery" in r["status"] for r in query())
        snapshot("recovery")
        key(18, 16, 82)
        key(18, 16, 82, delay=.5)
        wait(lambda: json.loads((data / "recovery.json").read_text())["pending"] == [])
        key(17, 74)
        key(117)
        focus("List")
        print("PASS focus, containment, recovery, 3 sizes", app.resources(), flush=True)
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


def trial(out, light, dpi):
    with tempfile.TemporaryDirectory(prefix="anova-access-") as tmp:
        root = Path(tmp)
        folder, data = root / "Documents", root / "Settings"
        folder.mkdir()
        for i in range(80):
            (folder / (f"{i:03}-資料-" + "long-name-"*9 + ".txt")).write_bytes(str(i).encode())
        before = {p.name:p.read_bytes() for p in folder.iterdir()}
        profile(data, [folder], light)
        pending = dict(id=1, started=1798390000, action="Rename", source=[68,58,92,97],
                       target=[68,58,92,98], artifact=None)
        (data / "recovery.json").write_text(json.dumps(dict(version=1,next=2,pending=[pending])))
        with launch(root, data) as app:
            if dpi is not None:
                assert app.dpi == dpi, (app.dpi, dpi)
            check(app, folder, data, out, light)
        assert before == {p.name:p.read_bytes() for p in folder.iterdir()}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, default=Path("target/m10-desktop"))
    parser.add_argument("--light", action="store_true")
    parser.add_argument("--dpi", type=int)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    trial(args.out, args.light, args.dpi)
