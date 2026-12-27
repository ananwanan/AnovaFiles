"""Run from the repository root on an unlocked disposable Windows desktop."""
import ctypes as c
import json, os, subprocess, tempfile, time, threading
from pathlib import Path
import psutil
from PIL import ImageGrab

out = Path(__file__).parent
u = c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
with tempfile.TemporaryDirectory(prefix="anova-m7-") as temp:
    root = Path(temp)
    folder = root / "Samples"
    folder.mkdir()
    for sub in ("North","South"):
        (folder/sub).mkdir()
        (folder/sub/"needle.txt").write_text("Search preview "+sub)
    (folder/"other.txt").write_text("Not a hit")
    states = os.environ.get("M7_STATES")=="1"
    filters=os.environ.get("M7_FILTERS")=="1"
    if filters:
        many=folder/"Many"
        many.mkdir()
        for i in range(50001):
            (many/f"{i:05}.dat").touch()
        deep=folder/"deep"
        for _ in range(130):
            deep=deep/"d"
            deep.mkdir(parents=True)
    if states:
        slow=folder/"deep"
        slow.mkdir()
        for i in range(7000):
            (slow/f"tree{i}").mkdir()
    session = root/"AnovaFiles/session.json"
    session.parent.mkdir()
    pane = dict(paths=[list(map(ord,str(folder)))],cursor=0,column=0,descending=False,hidden=False,query="")
    session.write_text(json.dumps(dict(version=1,light=False,active=0,tabs=[dict(side=0,ratio=.5,panes=[pane])])))
    app = subprocess.Popen(["target/release/anova-app.exe"],
                           env=dict(os.environ, LOCALAPPDATA=temp,
                                    ANOVA_DATA_DIR=str(session.parent), ANOVA_LANG="en"))
    proc = psutil.Process(app.pid)
    samples = []
    def sample():
        while app.poll() is None:
            try:
                samples.append([proc.memory_info().private,proc.num_threads(),proc.num_handles()])
            except psutil.Error:
                break
            time.sleep(.05)
    threading.Thread(target=sample,daemon=True).start()
    def pid(hwnd):
        owner = c.c_ulong()
        u.GetWindowThreadProcessId(hwnd,c.byref(owner))
        return owner.value
    def keys(*codes):
        assert pid(u.GetForegroundWindow())==app.pid
        for code in codes:
            u.keybd_event(code,0,0,0)
        for code in reversed(codes):
            u.keybd_event(code,0,2,0)
    handles = []
    try:
        time.sleep(2)
        @c.WINFUNCTYPE(c.c_bool,c.c_void_p,c.c_void_p)
        def collect(handle, _):
            if pid(handle)==app.pid and u.IsWindowVisible(handle):
                handles.append(handle)
            return True
        deadline=time.monotonic()+25
        while not handles and app.poll() is None and time.monotonic()<deadline:
            u.EnumWindows(collect,0)
            time.sleep(.25)
        time.sleep(.75)
        if handles and pid(u.GetForegroundWindow())!=app.pid:
            u.keybd_event(18,0,0,0)
            u.keybd_event(18,0,2,0)
            u.SetForegroundWindow(handles[0])
            time.sleep(.5)
        hwnd = u.GetForegroundWindow()
        assert pid(hwnd)==app.pid
        dpi = u.GetDpiForWindow(hwnd)
        if "M7_DPI" in os.environ:
            assert dpi==int(os.environ["M7_DPI"]),dpi
            if dpi>=192:
                assert u.MoveWindow(hwnd,32,32,2440,1300,1)
                time.sleep(.5)
        rect = (c.c_long*4)()
        u.GetClientRect(hwnd,rect)
        u.ClientToScreen(hwnd,c.byref(rect))
        rect[2] += rect[0]
        rect[3] += rect[1]
        print(dpi,list(rect))
        def snap(name):
            time.sleep(.65)
            assert u.GetForegroundWindow()==hwnd
            ImageGrab.grab(tuple(rect),all_screens=True).save(out/f"{dpi}-{name}.png")
        def click(x,y):
            assert u.GetForegroundWindow()==hwnd
            pos=round(x*dpi/96)+(round(y*dpi/96)<<16)
            for msg,flags in [(512,0),(513,1),(514,0)]:
                u.SendMessageW(hwnd,msg,flags,pos)
                time.sleep(.06)
        keys(17,16,70)
        time.sleep(.4)
        if filters:
            click(1055,64)
            time.sleep(2)
            snap("truncated")
            click(980,64)
            click(140,64)
            for char in "n*?.txt":
                u.SendMessageW(hwnd,0x102,ord(char),1)
            click(78,96)
            for char in "txt":
                u.SendMessageW(hwnd,0x102,ord(char),1)
            click(1055,64)
            time.sleep(1)
            snap("partial")
            keys(40)
            time.sleep(.2)
            click(1100,327)
            snap("sorted")
            keys(17,70)
            time.sleep(.3)
            for char in "absent":
                u.SendMessageW(hwnd,0x102,ord(char),1)
            snap("filtered")
            raise SystemExit(0)
        if states:
            click(1055,64)
            click(1115,64)
            snap("stop")
            keys(17,16,70)
            time.sleep(.2)
            for char in "absent":
                u.SendMessageW(hwnd,0x102,ord(char),1)
            keys(13)
            time.sleep(3)
            snap("empty")
            click(580,64)
            for char in str(folder/"missing"):
                u.SendMessageW(hwnd,0x102,ord(char),1)
            click(1055,64)
            snap("error")
            raise SystemExit(0)
        for char in "NEEDLE":
            keys(ord(char))
            time.sleep(.05)
        keys(13)
        if os.environ.get("M7_CLOSEOUT") == "1":
            snap("closeout-hits")
            for suffix, stage in [("*.txt", "invalid"), (".txt", "valid")]:
                click(78,96)
                keys(17,65)
                time.sleep(.2)
                for char in suffix:
                    u.SendMessageW(hwnd,0x102,ord(char),1)
                time.sleep(.2)
                keys(13)
                snap("closeout-"+stage)
            keys(40)
            time.sleep(.3)
            click(1068,129)
            snap("closeout-locate")
            keys(32)
            snap("closeout-preview")
            raise SystemExit(0)
        snap("hits")
        keys(40)
        time.sleep(.2)
        keys(32)
        snap("quick")
        keys(27)
        time.sleep(.3)
        if "M7_DPI" in os.environ:
            keys(113)
            snap("rename")
            keys(27)
            time.sleep(.3)
            keys(17,16,83)
            snap("split")
            print("Peak private, threads, handles",list(map(max,zip(*samples))))
            raise SystemExit(0)
        keys(16,121)
        time.sleep(3)
        assert pid(u.GetForegroundWindow())==app.pid
        ImageGrab.grab(tuple(rect),all_screens=True).save(out/f"{dpi}-shell.png")
        for _ in range(3):
            keys(27)
            time.sleep(.8)
            if u.GetForegroundWindow()==hwnd:
                break
        assert u.GetForegroundWindow()==hwnd
        keys(46)
        snap("recycle")
        keys(27)
        time.sleep(.2)
        keys(16,46)
        snap("permanent")
        keys(27)
        time.sleep(.2)
        keys(113)
        snap("rename")
        keys(17,65)
        time.sleep(.2)
        for char in "renamed.txt":
            u.SendMessageW(hwnd,0x102,ord(char),1)
        time.sleep(.3)
        keys(13)
        snap("renamed")
        assert (folder/"North/renamed.txt").read_text()=="Search preview North"
        assert (folder/"South/needle.txt").read_text()=="Search preview South"
        keys(17,16,70)
        time.sleep(.3)
        keys(13)
        snap("rerun")
        keys(40)
        time.sleep(.2)
        click(1068,129)
        snap("locate")

        time.sleep(.3)
        keys(17,16,70)
        time.sleep(.4)
        keys(13)
        snap("single")
        keys(17,16,83)
        snap("split")
        keys(17,117)
        time.sleep(.3)
        keys(17,84)
        time.sleep(.4)
        keys(17,9)
        snap("return")
        print("Peak private, threads, handles",list(map(max,zip(*samples))))
    finally:
        for h in handles:
            if pid(h)==app.pid:
                u.PostMessageW(h,16,0,0)
        try:
            app.wait(5)
        except subprocess.TimeoutExpired:
            app.kill()
            app.wait()
        assert app.returncode==0
