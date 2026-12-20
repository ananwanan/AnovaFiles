"""Run from the repository root on an unlocked disposable Windows desktop."""
import ctypes as c
import json, os, subprocess, tempfile, time, threading
from pathlib import Path
import psutil
from PIL import ImageGrab

out = Path(os.environ.get("M8_OUT", Path(__file__).parent))
out.mkdir(parents=True, exist_ok=True)
u = c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
with tempfile.TemporaryDirectory(prefix="anova-m8-") as temp:
    root = Path(temp)
    folder = root / "Samples"
    folder.mkdir()
    import zipfile
    trial=os.environ.get("M8_TRIAL","smoke")
    sentinel=root/"outside"
    sentinel.write_bytes(b"unchanged")
    with zipfile.ZipFile(folder/"sample.zip","w") as z:
        if trial in ("large","latency"):
            for i in range(32768):
                z.writestr(f"item-{i:05}.txt",b"")
        elif trial in ("cancel","interrupt","compete"):
            for i in range(256):
                z.writestr(f"file-{i}.dat",bytes(1<<20))
        else:
            z.writestr("hello.txt",b"Hello ZIP",zipfile.ZIP_DEFLATED)
    session = root/"AnovaFiles/session.json"
    session.parent.mkdir()
    pane = dict(paths=[list(map(ord,str(folder)))],cursor=0,column=0,descending=False,hidden=False,query="")
    tabs=[dict(side=0,ratio=.5,panes=[pane])]
    if trial=="compete":
        other=root/"Other"
        dest=root/"Target"
        other.mkdir()
        dest.mkdir()
        (other/"needle.txt").write_bytes(b"ZIP search and preview")
        def view(path):
            return dict(pane,paths=[list(map(ord,str(path)))])
        tabs.append(dict(side=0,ratio=.5,panes=[view(other),view(dest)]))
    if trial in ("large","latency"):
        tabs*=5
    if trial=="scroll":
        for i in range(45):
            (folder/f"file{i:02}.txt").touch()
        tabs*=2
    session.write_text(json.dumps(dict(version=1,light=False,active=0,tabs=tabs)))
    app = subprocess.Popen(["target/release/anova-app.exe"],env=dict(os.environ,LOCALAPPDATA=temp))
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
        if "M8_DPI" in os.environ:
            assert dpi==int(os.environ["M8_DPI"]),dpi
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
        keys(40)
        time.sleep(.3)
        extracted=folder/"sample.zip.extracted"
        if trial=="latency":
            assert dpi==120
        if trial=="drop":
            data=root/"incoming.txt"
            data.write_text("drag test")
            def drag():
                point=(c.c_long*2)()
                u.GetCursorPos(point)
                try:
                    source=subprocess.Popen(["powershell.exe","-STA","-NoProfile","-File",str(out/"source.ps1"),str(data)],stdout=subprocess.PIPE)
                    try:
                        for _ in range(80):
                            h=u.FindWindowW(None,"M8 OLE source")
                            if h and pid(h)==source.pid:
                                break
                            time.sleep(.1)
                        assert h and pid(h)==source.pid
                        u.SetForegroundWindow(h)
                        time.sleep(.4)
                        cp=(c.c_long*2)(60,60)
                        u.ClientToScreen(h,c.byref(cp))
                        x,y=cp
                        def owner(x,y):
                            return pid(u.WindowFromPoint(c.c_longlong(x+(y<<32))))
                        assert owner(x,y)==source.pid
                        dstx,dsty=rect[0]+640,rect[1]+480
                        assert owner(dstx,dsty)==app.pid
                        u.SetCursorPos(x,y)
                        time.sleep(.15)
                        u.mouse_event(2,0,0,0,0)
                        try:
                            time.sleep(.2)
                            for step in range(1,32):
                                u.SetCursorPos(x+(dstx-x)*step//31,y+(dsty-y)*step//31)
                                time.sleep(.04)
                            time.sleep(.3)
                            assert owner(dstx,dsty)==app.pid
                        finally:
                            u.mouse_event(4,0,0,0,0)
                        result=source.communicate(timeout=5)[0]
                    finally:
                        if source.poll() is None:
                            source.kill()
                            source.wait()
                    u.SetForegroundWindow(hwnd)
                    print(result)
                    time.sleep(.6)
                    return result.strip()
                finally:
                    u.SetCursorPos(*point)
            keys(13)
            time.sleep(.65)
            assert drag()==b"None"
            assert not (folder/data.name).exists()
            keys(8)
            time.sleep(.6)
            time.sleep(.65)
            assert drag()==b"Copy"
            assert (folder/data.name).read_text()=="drag test"
            raise SystemExit(0)
        if trial=="latency":
            import statistics
            u.GetDC.restype=c.c_void_p
            dc=c.c_void_p(u.GetDC(0))
            pixel=lambda:c.windll.gdi32.GetPixel(dc,rect[0]+500,rect[1]+174)
            try:
                start=time.perf_counter()
                keys(13)
                color=41+63*256+102*65536
                while pixel()!=color:
                    assert time.perf_counter()-start<5
                print("Selected first row ms",1000*(time.perf_counter()-start))
                delays=[]
                for i in range(40):
                    time.sleep(.06)
                    before=pixel()
                    start=time.perf_counter()
                    keys(40 if i%2==0 else 38)
                    while pixel()==before:
                        assert time.perf_counter()-start<2
                    delays.append(1000*(time.perf_counter()-start))
                print("ms median, nearest rank p95, max",statistics.median(delays),sorted(delays)[37],max(delays))
                print(delays)
            finally:
                u.ReleaseDC(0,dc)
            raise SystemExit(0)
        if trial=="compete":
            keys(17,18,69)
            start=time.perf_counter()
            while not extracted.exists():
                assert time.perf_counter()-start<5
            keys(17,9)
            time.sleep(.12)
            keys(40)
            time.sleep(.05)
            keys(17,16,67)
            print("Stages at copy submission",len(list(extracted.glob("*.tmp"))))
            time.sleep(.07)
            keys(17,16,70)
            time.sleep(.1)
            for char in "NEEDLE":
                keys(ord(char))
                time.sleep(.02)
            keys(13)
            print("Stages at search submission",len(list(extracted.glob("*.tmp"))))
            time.sleep(.12)
            keys(40)
            time.sleep(.05)
            keys(32)
            print("Stages at preview request",len(list(extracted.glob("*.tmp"))))
            snap("compete")
            while not (dest/"needle.txt").exists():
                assert time.perf_counter()-start<15
                time.sleep(.05)
            assert (dest/"needle.txt").read_bytes()==(other/"needle.txt").read_bytes()
            assert len(list(extracted.glob("*.dat")))==256
            print("Peak private, threads, handles",list(map(max,zip(*samples))))
            raise SystemExit(0)
        if trial=="scroll":
            for _ in range(45):
                keys(40)
                time.sleep(.04)
            snap("scroll")
            # Locate the selected last row in the dark theme at native scale.
            def selected_row(name):
                from PIL import Image
                with Image.open(out/f"{dpi}-{name}.png") as capture:
                    x=round(400*dpi/96)
                    rows=[y for y in range(capture.height//2,capture.height)
                          if capture.getpixel((x,y))[:3]==(41,63,102)]
                    assert len(rows)>=round(16*dpi/96), (dpi,rows)
                    return rows[len(rows)//2]
            y=selected_row("scroll")
            pos=round(272*dpi/96)+(y<<16)
            for _ in range(2):
                for msg,flags in [(512,0),(513,1),(514,0)]:
                    u.SendMessageW(hwnd,msg,flags,pos)
                    time.sleep(.035)
            snap("scrolled-zip")
            assert not extracted.exists()
            keys(17,9)
            time.sleep(.45)
            keys(17,9)
            time.sleep(.45)
            keys(8)
            snap("returned")
            assert abs(selected_row("returned")-y)<=round(28*dpi/96)
            raise SystemExit(0)
        if trial in ("interrupt","cancel"):
            if trial=="cancel":
                keys(17,74)
                time.sleep(.3)
            keys(17,18,69)
            start=time.perf_counter()
            while not extracted.exists() or len(list(extracted.iterdir()))<5:
                assert time.perf_counter()-start<6
            print("Stage detected ms",1000*(time.perf_counter()-start))
            start=time.perf_counter()
            if trial=="interrupt":
                app.kill()
                app.wait()
                leftovers=list(extracted.iterdir())
                assert all(p.suffix==".tmp" for p in leftovers)
                print("Orphan stages",len(leftovers))
            else:
                keys(18,88)
                while extracted.exists():
                    assert time.perf_counter()-start<6
                print("Cancel to cleanup ms",1000*(time.perf_counter()-start))
                snap("cancel")
            print("Peak private, threads, handles",list(map(max,zip(*samples))))
            raise SystemExit(0)
        if trial=="denied":
            import csv
            sid=next(csv.reader([subprocess.check_output(["whoami","/user","/fo","csv","/nh"]).decode(errors="replace")]))[-1]
            def acl(*args):
                subprocess.run(["icacls",str(folder),*args],check=True,stdout=subprocess.DEVNULL)
            acl("/deny",f"*{sid}:(AD,WD)")
            try:
                keys(17,18,69)
                snap("denied")
                assert not extracted.exists()
            finally:
                acl("/remove:d","*"+sid)
            raise SystemExit(0)
        if trial in ("large","latency"):
            start=time.perf_counter()
            keys(13)
            time.sleep(.4)
            assert u.GetForegroundWindow()==hwnd
            ImageGrab.grab(tuple(rect),all_screens=True).save(out/f"{dpi}-large.png")
            print("Capture completed ms",1000*(time.perf_counter()-start))
            keys(17,65)
            time.sleep(.2)
            keys(46)
            keys(17,18,69)
            keys(17,18,90)
            time.sleep(.35)
            assert len(list(folder.iterdir()))==1
            for _ in range(4):
                keys(17,9)
                time.sleep(.18)
                keys(40)
                time.sleep(.07)
                keys(13)
                time.sleep(.18)
            for _ in range(20):
                keys(116)
                time.sleep(.01)
                keys(27)
                keys(17,9)
            keys(116)
            print("Peak private, threads, handles",list(map(max,zip(*samples))))
            raise SystemExit(0)
        keys(13)
        snap("catalog")
        keys(8)
        time.sleep(.5)
        keys(17,18,69)
        snap("extract")
        assert (folder/"sample.zip.extracted/hello.txt").read_bytes()==b"Hello ZIP"
        keys(40)
        time.sleep(.4)
        keys(17,18,90)
        snap("create")
        with zipfile.ZipFile(folder/"sample.zip.zip") as z:
            assert z.read("sample.zip")== (folder/"sample.zip").read_bytes()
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
        assert sentinel.read_bytes()==b"unchanged"
        if trial!="interrupt":
            assert app.returncode==0
