"""Run on an unlocked Windows desktop from the repo root after a release build."""
import ctypes as c
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
from ctypes import wintypes as w

from PIL import ImageGrab
import psutil

out = Path(os.environ.get("M9_OUT", Path(__file__).parent))
out.mkdir(parents=True, exist_ok=True)
u = c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
dpi = u.GetDpiForSystem()
if "M9_DPI" in os.environ:
    assert dpi == int(os.environ["M9_DPI"]), dpi
light = os.environ.get("M9_LIGHT") == "1"
count = int(os.environ.get("M9_COUNT", "4"))
assert 4 <= count <= 10000
tag = f'{dpi}-{"light" if light else "dark"}-{count}'
print(tag, flush=True)


def pane(path):
    return dict(paths=[list(map(ord, str(path)))], cursor=0, column=0,
                descending=False, hidden=False, query="")


def owner(hwnd):
    pid = w.DWORD()
    u.GetWindowThreadProcessId(hwnd, c.byref(pid))
    return pid.value


def wait(predicate, limit=15):
    start = time.perf_counter()
    while not predicate():
        if time.perf_counter() - start > limit:
            raise TimeoutError(predicate)
        time.sleep(.025)
    return round((time.perf_counter() - start) * 1000, 2)


with tempfile.TemporaryDirectory(prefix="anova-m9-") as tmp:
    root = Path(tmp)
    folder = root / "Records"
    folder.mkdir()
    sentinel = root / "outside"
    sentinel.write_bytes(b"outside")
    names = ["example.tar.gz", "README", "folder.v1", "照片.png"]
    names.extend(f"item-{i:06}.txt" for i in range(count - 4))
    for name in names:
        if name == "folder.v1":
            (folder / name).mkdir()
            (folder / name / "child").write_bytes(b"child")
        else:
            (folder / name).write_bytes(name.encode())
    extra = os.getenv("M9_EXTRA")
    if extra:
        assert extra in ("large", "manifest", "replace", "preview", "matrix")
        assert dpi in (96,120,144,192) and count == 4 and not os.getenv("M9_RECYCLE")
        report = root / "out.json"
        if extra == "matrix":
            (folder / "twin").write_bytes(b"README")
        if extra in ("large", "replace"):
            with (folder / "large.bin").open("wb") as handle:
                handle.truncate(4294967297)
        if extra == "manifest":
            import hashlib
            digest = hashlib.sha256(b"README").hexdigest()
            outside = root / "other"
            outside.mkdir()
            (outside / "README").write_bytes(b"README")
            junction = folder / "junction"
            subprocess.run(["cmd", "/c", "mklink", "/J", str(junction), str(outside)], check=True)
            manifest = folder / "list.sha256"
            manifest.write_text(chr(10).join(
                digest + " *" + name for name in
                ["README", "junction/README", "../outside", "missing"]), encoding="utf-8-sig")
    recycle_trial = os.getenv("M9_RECYCLE")
    if recycle_trial:
        assert dpi in (96,120,144,192) and count == 4 and not os.getenv("M9_TOOLS")
        for name in ["copy1", "copy2", "copy3"]:
            (folder / name).write_bytes(b"verified fixture")
    session = root / "AnovaFiles/session.json"
    session.parent.mkdir()
    tabs = [dict(side=0, ratio=.5, panes=[pane(folder)])]
    regression = os.environ.get("M9_REGRESSION") == "1"
    if regression:
        left, right = root / "Source", root / "Target"
        left.mkdir()
        right.mkdir()
        (left / "one.txt").write_bytes(b"move me")
        tabs.append(dict(side=0, ratio=.5, panes=[pane(left), pane(right)]))
    session.write_text(json.dumps(dict(version=1, light=light, active=0, tabs=tabs)))
    app = subprocess.Popen(["target/release/anova-app.exe"], env=dict(os.environ, LOCALAPPDATA=tmp))
    proc = psutil.Process(app.pid)
    handles = []

    @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def collect(handle, unused):
        if owner(handle) == app.pid and u.IsWindowVisible(handle):
            handles.append(handle)
        return True

    def foreground():
        return owner(u.GetForegroundWindow()) == app.pid

    def keys(*codes):
        assert foreground()
        for code in codes:
            u.keybd_event(code, 0, 0, 0)
        for code in reversed(codes):
            u.keybd_event(code, 0, 2, 0)

    def snap(label):
        assert foreground()
        rect = w.RECT()
        u.GetClientRect(hwnd, c.byref(rect))
        origin = w.POINT()
        u.ClientToScreen(hwnd, c.byref(origin))
        box = origin.x, origin.y, origin.x+rect.right, origin.y+rect.bottom
        ImageGrab.grab(box, all_screens=True).save(out / f"{tag}-{label}.png")

    def click(x, y):
        assert foreground()
        point = round(x*dpi/96) + (round(y*dpi/96)<<16)
        for msg, flags in [(512,0), (513,1), (514,0)]:
            u.SendMessageW(hwnd, msg, flags, point)
            time.sleep(.06)

    def verify(prefix):
        assert {p.name for p in folder.iterdir()} == {prefix+n for n in names}
        for name in names:
            path = folder / (prefix + name)
            if name == "folder.v1":
                assert (path / "child").read_bytes() == b"child"
            else:
                assert path.read_bytes() == name.encode()

    def rows():
        origin = w.POINT()
        u.ClientToScreen(hwnd, c.byref(origin))
        scale = dpi / 96
        # Sample the second through fifth rows below the preview header.
        x, y = origin.x+round(337*scale), origin.y+round(186*scale)
        return ImageGrab.grab((x,y,x+round(335*scale),y+round(105*scale)))

    try:
        wait(lambda: u.EnumWindows(collect, 0) and handles, 30)
        time.sleep(1)
        if not foreground():
            u.keybd_event(18, 0, 0, 0)
            u.keybd_event(18, 0, 2, 0)
            u.SetForegroundWindow(handles[0])
            wait(foreground)
        hwnd = u.GetForegroundWindow()
        assert u.GetDpiForWindow(hwnd) == dpi
        u.ShowWindow(hwnd, 3)
        time.sleep(2.5 if count < 1000 else 3)
        if extra:
            rect = w.RECT()
            u.GetClientRect(hwnd, c.byref(rect))
            assert rect.right * 96 >= 1000 * dpi and rect.bottom * 96 >= 621 * dpi, (rect.right, rect.bottom)

            def enter(path):
                click(240, 178)
                keys(17, 65)
                time.sleep(.25)
                for char in str(path):
                    u.SendMessageW(hwnd, 0x102, ord(char), 1)
                time.sleep(.3)

            click(508, 116)
            time.sleep(.5)
            if extra == "matrix":
                journal = session.parent / "tasks.json"

                def trace():
                    return json.loads(journal.read_text(encoding="utf-8"))["rows"] if journal.exists() else []

                def inspect(name, x, y):
                    before = len(trace())
                    click(x, y)
                    wait(lambda: len(trace()) > before, 6)
                    time.sleep(.25)
                    print(name, trace()[0], flush=True)
                    assert "Completed" in trace()[0]
                    snap(name)
                    u.ShowWindow(hwnd, 9)
                    for size, width, height in [("normal", 1120, 680), ("small", 840, 570)]:
                        u.MoveWindow(hwnd, 10, 10, round(width*dpi/96), round(height*dpi/96), True)
                        time.sleep(.35)
                        snap(name+"-"+size)
                    u.ShowWindow(hwnd, 3)
                    time.sleep(.4)

                inspect("checksums", 48, 214)
                assert "5 rows" in trace()[0]
                inspect("duplicates", 64, 253)
                assert "2 rows" in trace()[0]
                inspect("storage", 170, 253)
                assert "5 rows" in trace()[0]
                rect = w.RECT()
                u.GetClientRect(hwnd, c.byref(rect))
                click(round(rect.right*96/dpi*.93), 385)
                time.sleep(.25)
                click(112, 320)
                time.sleep(.5)
                snap("drilled")
                assert "Drill Completed" in trace()[0] and "1 rows" in trace()[0]
                assert all((folder/name).exists() for name in names)
                print("PASS matrix", tag, proc.memory_info().peak_wset)
                raise SystemExit(0)
            if extra == "manifest":
                enter(manifest)
                click(180, 214)
            else:
                click(49, 214)
                time.sleep(.4)
                if extra == "large":
                    snap("progress")
                    click(274, 31)
                    time.sleep(.55)
                    snap("cancelled")
                    click(49, 214)
                    time.sleep(7)
                if extra == "replace":
                    click(170, 253)
                    time.sleep(4)
                if extra == "preview":
                    time.sleep(.5)
                    click(510, 253)
                    time.sleep(.8)
                    snap("quick")
                    keys(27)
            time.sleep(.9)
            snap(extra)
            enter(report)
            click(250, 214)
            wait(report.exists, 4)
            rows = json.loads(report.read_text(encoding="utf-8"))
            if extra == "manifest":
                assert sum(r["status"] == "SHA256 Matched" for r in rows) == 1
                assert any("reparse" in r["status"].lower() for r in rows)
                assert len(rows) == 4 and sum(not r["digest"] for r in rows) == 3
                assert (outside / "README").read_bytes() == b"README"
            elif extra == "large":
                assert any(r["logical"] == 4294967297 and len(r["digest"]) == 64 for r in rows)
            elif extra == "replace":
                assert len(rows) == 5 and not any(r["digest"] for r in rows)
            else:
                assert len(rows) == 4
            print("PASS", extra, proc.memory_info().peak_wset)
            raise SystemExit(0)
        if recycle_trial:
            rect = w.RECT()
            u.GetClientRect(hwnd, c.byref(rect))
            assert rect.right * 96 >= 1000 * dpi and rect.bottom * 96 >= 621 * dpi, (rect.right, rect.bottom)
            for label, x, y in [("tools", 508, 116), ("group", 65, 253),
                                ("marked", 46, 324), ("review", 517, 324)]:
                click(x, y)
                time.sleep(.8)
                snap(label)
            assert all((folder / f"copy{i}").read_bytes() == b"verified fixture"
                       for i in range(1, 4))
            if recycle_trial == "changed":
                (folder / "copy1").write_bytes(b"modified")
            click(622, 324)
            time.sleep(1.5)
            snap(recycle_trial)
            if recycle_trial == "changed":
                assert (folder / "copy1").read_bytes() == b"modified"
                assert all((folder / name).read_bytes() == b"verified fixture"
                           for name in ["copy2", "copy3"])
            else:
                wait(lambda: len(list(folder.glob("copy*"))) == 1, 5)
                assert (folder / "copy1").read_bytes() == b"verified fixture"
            assert all((folder / name).exists() for name in names)
            print("PASS", recycle_trial)
            raise SystemExit(0)
        if os.getenv("M9_TOOLS"):
            snap("start")
            for step in os.getenv("M9_TOOLS").split(";"):
                if step == "start":
                    continue
                label,x,y=step.split(",")
                click(int(x),int(y))
                time.sleep(.65)
                snap(label)
            raise SystemExit(0)
        keys(40)
        time.sleep(.2)
        keys(113)
        time.sleep(.35)
        snap("single")
        keys(27)
        time.sleep(.4)
        keys(117)
        time.sleep(.2)
        keys(17, 65)
        time.sleep(.25)
        keys(17, 18, 82)
        time.sleep(3 if count >= 1000 else .65)
        baseline = rows().tobytes()
        snap("editor")
        if os.environ.get("M9_RULES") == "1":
            assert dpi == 192 and count == 4
            click(120, 318)  # Template on the 2048 x 1536 test desktop.
            time.sleep(.6)
            snap("template")
            keys(17, 65)
            time.sleep(.2)
            for char in "duplicate":
                u.SendMessageW(hwnd, 0x102, ord(char), 1)
            time.sleep(.6)
            snap("conflict")
            keys(17,13)
            time.sleep(.5)
            verify("")
            keys(17,78)
            time.sleep(.4)
            snap("two-rules")
        keys(27)
        time.sleep(.45)
        keys(17, 65)
        time.sleep(.25)
        keys(113)
        if count >= 100 and not os.environ.get("M9_CANCEL"):
            print("F2 to matching preview ms",wait(lambda: rows().tobytes()==baseline,30))
        else:
            time.sleep(.45)
        for char in "new-":
            assert foreground()
            u.SendMessageW(hwnd, 0x102, ord(char), 1)
            time.sleep(.04)
        if count >= 100 and not os.environ.get("M9_CANCEL"):
            def populated():
                image = rows()
                return image.tobytes()!=baseline and len(image.getcolors(4096) or [])>20
            print("After burst to repainted rows ms",wait(populated,30))
            time.sleep(.4)
            times=[]
            for _ in range(8):
                before=rows().tobytes()
                x,y=round(600*dpi/96),round(280*dpi/96)
                u.SendMessageW(hwnd,0x20A,(-120 & 65535)<<16,x+(y<<16))
                times.append(wait(lambda: rows().tobytes()!=before,2))
                time.sleep(.25)
            print("Wheel to observed change ms",times)
        else:
            time.sleep(.9)
        snap("preview")
        print("Peak working set", proc.memory_info().peak_wset, flush=True)
        keys(17, 13)
        try:
            if os.environ.get("M9_CANCEL") == "1":
                wait(lambda: (folder / "new-README").exists(), 15)
                keys(18, 88)
                print("Cancel to journal removal ms", wait(
                    lambda: not list(folder.glob(".anova-rename-*.jsonl"))))
                time.sleep(.5)
                snap("cancelled")
                verify("")
                print("PASS cancellation", tag)
                raise SystemExit(0)
            print("Apply to last observed name ms", wait(lambda: all(
                (folder / ("new-" + n)).exists() for n in names), 90 if count > 100 else 6))
            time.sleep(.8)
            verify("new-")
            time.sleep(.45)
            snap("tasks")
            keys(17, 74)
            time.sleep(.35)
            keys(117)
            time.sleep(.2)
            keys(17, 18, 85)
            print("Undo to last observed name ms", wait(lambda: all(
                (folder / n).exists() for n in names), 90 if count > 100 else 6))
            time.sleep(.8)
            verify("")
            snap("restored")
            if regression:
                keys(17, 9)
                time.sleep(.8)
                keys(40)
                time.sleep(.25)
                keys(113)
                time.sleep(.4)
                keys(17, 65)
                time.sleep(.1)
                for char in "two.txt":
                    assert foreground()
                    u.SendMessageW(hwnd, 0x102, ord(char), 1)
                keys(13)
                wait(lambda: (left / "two.txt").exists(), 4)
                time.sleep(.65)
                keys(117)
                keys(17, 65)
                time.sleep(.3)
                keys(17, 16, 77)
                wait(lambda: (right / "two.txt").exists(), 4)
                assert not (left / "two.txt").exists()
                assert (right / "two.txt").read_bytes() == b"move me"
                time.sleep(.7)
                snap("move")
                keys(17, 117)
                time.sleep(.4)
                keys(17, 65)
                time.sleep(.25)
                keys(16, 46)
                time.sleep(.45)
                snap("confirm")
                # Only the one synthetic item in this dedicated pane.
                assert list(right.iterdir()) == [right / "two.txt"] and foreground()
                rect = w.RECT()
                u.GetClientRect(hwnd, c.byref(rect))
                x = rect.right//2 + round(185*dpi/96)
                y = rect.bottom//2 + round(24*dpi/96)
                for msg, flags in [(512,0), (513,1), (514,0)]:
                    u.SendMessageW(hwnd, msg, flags, x+(y<<16))
                    time.sleep(.06)
                wait(lambda: not (right / "two.txt").exists(), 4)
                verify("")
        except Exception:
            snap("failed")
            raise
    finally:
        for h in handles:
            if owner(h) == app.pid:
                u.PostMessageW(h, 16, 0, 0)
        try:
            app.wait(10)
        except subprocess.TimeoutExpired:
            app.kill()
            app.wait()
        assert sentinel.read_bytes() == b"outside"
        assert app.returncode == 0
    print("PASS", tag)
