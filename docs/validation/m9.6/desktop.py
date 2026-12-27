"""Run from the repository root on an unlocked disposable Windows desktop."""
import ctypes as c
import shutil, sqlite3
import json, os, subprocess, tempfile, time, threading
from pathlib import Path
import psutil
from PIL import ImageGrab

out = Path("target/index-desktop")
out.mkdir(exist_ok=True)
u = c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
with tempfile.TemporaryDirectory(prefix="anova-m96-") as temp:
    root = Path(temp)
    folder = root / "Samples"
    folder.mkdir()
    for sub in ("North","South"):
        (folder/sub).mkdir()
        (folder/sub/"needle.txt").write_text("Search preview "+sub)
    (folder/"other.txt").write_text("Not a hit")
    shutil.copyfile("docs/validation/m8/tree.zip",folder/"reference.zip")
    session=root/"AnovaFiles/session.json"
    session.parent.mkdir()
    pane = dict(paths=[list(map(ord,str(folder)))],cursor=0,column=0,descending=False,hidden=False,query="")
    session.write_text(json.dumps(dict(version=1,light=os.getenv("ANOVA_LIGHT")=="1",active=0,tabs=[dict(side=0,ratio=.5,panes=[pane])])))
    app = subprocess.Popen([os.getenv("ANOVA_TEST_BINARY", "target/release/anova-app.exe")],
                           env=dict(os.environ, ANOVA_DATA_DIR=str(session.parent), ANOVA_LANG="en"))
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
        print("DPI",dpi,"client pixels",rect[2]-rect[0],rect[3]-rect[1])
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
        width=(rect[2]-rect[0])*96/dpi
        snap("search")
        click(width-195,128)
        snap("manager")
        click(width-155,163)
        time.sleep(.75)
        snap("added")
        db=session.parent/"Index/files.db"
        assert db.is_file(), "No database"
        def verify(files):
            end=time.monotonic()+10
            while time.monotonic()<end:
                connection=sqlite3.connect(db.as_uri()+"?mode=ro",uri=True)
                try:
                    row=connection.execute("select state,files,dirs from roots").fetchone()
                    if row==("ready",files,2):
                        print("Published",row)
                        return
                finally:
                    connection.close()
                time.sleep(.1)
            raise AssertionError(row)
        verify(4)
        click(width-254,128)
        click(130,64)
        for char in "needle":
            u.SendMessageW(hwnd,0x102,ord(char),1)
        keys(13)
        snap("results")
        (folder/"North"/"needle2.txt").write_text("new watcher result")
        verify(5)
        snap("stale")
        click(width-145,64)
        snap("refreshed")
        click(120,64)
        keys(17,65)
        time.sleep(.15)
        for char in "reference.zip":
            u.SendMessageW(hwnd,0x102,ord(char),1)
        keys(13)
        snap("archive-hit")
        keys(117)
        time.sleep(.2)
        keys(40)
        keys(13)
        snap("archive-open")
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
