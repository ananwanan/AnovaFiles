"""Run from the repository root on an unlocked disposable Windows desktop."""
import ctypes as c
import json, os, subprocess, tempfile, time, threading
from pathlib import Path
import psutil
from PIL import Image, ImageGrab, ImageDraw

retention = os.environ.get("M6_RETENTION")=="1"
resize = os.environ.get("M6_RESIZE")=="1"
stress = os.environ.get("M6_STRESS")=="1"
quick = os.environ.get("M6_QUICK")=="1"
media = os.environ.get("M6_MEDIA") == "1"
pdf = os.environ.get("M6_PDF") == "1"
extra = os.environ.get("M6_EXTRA") == "1"
profile = os.environ.get("M6_PROFILE") == "1"
out = Path(__file__).parent
u = c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
with tempfile.TemporaryDirectory(prefix="anova-m6-") as temp:
    root = Path(temp)
    folder = root / "Samples"
    folder.mkdir()
    (folder/"alpha.rs").write_text("// Local preview\npub fn greet() {\n    let message = \"Hello, Anova\";\n}\n"*120)
    image = Image.new("RGBA",(960,640),(22,56,95,255))
    draw = ImageDraw.Draw(image)
    draw.ellipse((300,140,660,500),fill=(32,207,184,255))
    draw.ellipse((390,230,570,410),fill=(0,0,0,0))
    if profile:
        image=image.resize((8000,4000))
    image.save(folder/"beta.png")
    if media:
        from imageio_ffmpeg import get_ffmpeg_exe
        for name,source in (("01.wav","sine=frequency=440:duration=6"),("02.mp4","testsrc2=size=640x360:rate=24:duration=6")):
            subprocess.run([get_ffmpeg_exe(),"-loglevel","error","-f","lavfi","-i",source,str(folder/name)],check=True)
    if pdf:
        from reportlab.pdfgen.canvas import Canvas
        document = folder/"00.pdf"
        canvas = Canvas(str(document),pagesize=(480,640))
        for i in (1,2):
            canvas.setFont("Helvetica-Bold",40)
            canvas.drawString(40,500,f"Preview page {i}")
            canvas.setFillColorRGB(.08,.3*i,.65)
            canvas.rect(40,100,400,320,fill=1,stroke=0)
            canvas.showPage()
        canvas.save()
    session = root/"AnovaFiles/session.json"
    session.parent.mkdir()
    pane = dict(paths=[list(map(ord,str(folder)))],cursor=0,column=0,descending=False,hidden=False,query="")
    session.write_text(json.dumps(dict(version=1,light=False,active=0,tabs=[dict(side=0,ratio=.5,panes=[pane])])))
    if stress:
        target=root/"Million"
        target.mkdir()
        begin=time.monotonic()
        for index in range(1000000):
            with (target/f"{index:07}.txt").open("xb"):
                pass
        print("Fixture seconds",time.monotonic()-begin,flush=True)
        with (folder/"000.bin").open("xb") as data:
            data.truncate(2<<30)
        other=dict(pane,paths=[list(map(ord,str(target)))])
        session.write_text(json.dumps(dict(version=1,light=False,preview=True,active=0,tabs=[dict(side=0,ratio=.5,panes=[pane,other])])))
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
    gpu = {}
    def measure(stage):
        if not profile:
            return
        command = r"""$c=(Get-Counter '\GPU Process Memory(*)\Dedicated Usage','\GPU Process Memory(*)\Shared Usage').CounterSamples | Where-Object { $_.InstanceName -like 'pid_PROCESSID_*' }
        @($c | Select-Object Path,CookedValue) | ConvertTo-Json -Compress""".replace("PROCESSID",str(app.pid))
        gpu[stage] = dict(counters=json.loads(subprocess.check_output(["pwsh","-NoProfile","-Command",command],creationflags=subprocess.CREATE_NO_WINDOW)),process=samples[-1])
    try:
        time.sleep(2)
        handles = []
        @c.WINFUNCTYPE(c.c_bool,c.c_void_p,c.c_void_p)
        def collect(handle, _):
            if pid(handle)==app.pid and u.IsWindowVisible(handle):
                handles.append(handle)
            return True
        u.EnumWindows(collect,0)
        if handles and pid(u.GetForegroundWindow())!=app.pid:
            u.keybd_event(18,0,0,0)
            u.keybd_event(18,0,2,0)
            u.SetForegroundWindow(handles[0])
            time.sleep(.5)
        hwnd = u.GetForegroundWindow()
        assert pid(hwnd)==app.pid
        dpi = u.GetDpiForWindow(hwnd)
        rect = (c.c_long*4)()
        u.GetClientRect(hwnd,rect)
        u.ClientToScreen(hwnd,c.byref(rect))
        rect[2] += rect[0]
        rect[3] += rect[1]
        print(dpi,list(rect))
        def snap(name):
            time.sleep(.65)
            assert u.GetForegroundWindow()==hwnd
            if profile:
                return
            if not extra or name.startswith("check"):
                ImageGrab.grab(tuple(rect),all_screens=True).save(out/f"{dpi}-{name}.png")
        if stress:
            time.sleep(5)
            keys(117)
            time.sleep(.3)
            keys(40)
            snap("stress-start")
            begin=time.monotonic()
            keys(17,16,67)
            time.sleep(.2)
            keys(40)
            for _ in range(14):
                time.sleep(.035)
                keys(40)
                time.sleep(.035)
                keys(38)
            snap("stress-busy")
            for _ in range(4):
                keys(17,18,80)
                time.sleep(.2)
            copied=target/"000.bin"
            while not copied.exists() and time.monotonic()-begin<60:
                time.sleep(.1)
            print("First destination check with file, seconds",time.monotonic()-begin,flush=True)
            time.sleep(5)
            snap("stress-copied")
            assert copied.stat().st_size==2<<30
            keys(17,84)
            time.sleep(1)
            keys(17,9)
            time.sleep(6)
            snap("stress-restored")
            (out/"stress.json").write_text(json.dumps(dict(samples=len(samples),fields=["private_bytes","threads","handles"],peak=list(map(max,zip(*samples))),final=samples[-1]),indent=2))
            raise SystemExit(0)
        if quick:
            keys(117)
            time.sleep(.2)
            keys(40)
            time.sleep(.3)
            keys(32)
            snap("quick")
            keys(27)
            snap("quick-close")
            keys(113)
            time.sleep(.45)
            keys(32)
            snap("quick-modal")
            keys(27)
            time.sleep(.3)
            keys(117)
            time.sleep(.25)
            keys(16,40)
            time.sleep(.25)
            keys(32)
            snap("quick-multiple")
            keys(17,70)
            time.sleep(.3)
            keys(65)
            keys(32)
            keys(66)
            snap("quick-input")
            raise SystemExit(0)
        keys(17,18,80)
        time.sleep(.3)
        keys(117)
        time.sleep(.25)
        keys(40)
        if retention:
            readings = []
            for cycle in range(101):
                keys(40)
                time.sleep(.23)
                keys(38)
                time.sleep(.23)
                if cycle%5==0:
                    keys(17,18,80)
                    time.sleep(.2)
                    keys(17,18,80)
                    time.sleep(.3)
                if cycle%10==0:
                    time.sleep(.5)
                    readings.append([cycle,*samples[-1]])
            snap("retention")
            (out/"retention.json").write_text(json.dumps(dict(fields=["cycle","private_bytes","threads","handles"],peak=list(map(max,zip(*samples))),readings=readings),indent=2))
            raise SystemExit(0)
        if resize:
            snap("before-drag")
            pt=(c.c_long*2)()
            u.GetCursorPos(pt)
            try:
                x=rect[2]-round(357*dpi/96)
                y=(rect[1]+rect[3])//2
                u.SetCursorPos(x,y)
                time.sleep(.2)
                assert u.GetForegroundWindow()==hwnd
                u.mouse_event(2,0,0,0,0)
                for i in range(18):
                    u.SetCursorPos(x+i*6,y)
                    time.sleep(.03)
            finally:
                u.mouse_event(4,0,0,0,0)
                u.SetCursorPos(*pt)
            snap("after-drag")
            saved=json.loads(session.read_text())
            print("preview",saved.get("preview"),"width",saved.get("preview_width"))
            assert saved["preview"] and 200<=saved["preview_width"]<360
            raise SystemExit(0)
        if media:
            for kind in ("wav","mp4"):
                snap(kind+"-idle")
                keys(18,117)
                time.sleep(.3)
                keys(13)
                time.sleep(.55)
                snap(kind+"-play")
                if kind=="wav" and os.environ.get("M6_METER")=="1":
                    from pycaw.pycaw import AudioUtilities, IAudioMeterInformation
                    meters = [s._ctl.QueryInterface(IAudioMeterInformation) for s in AudioUtilities.GetAllSessions() if s.ProcessId==app.pid]
                    peaks=[]
                    for _ in range(20):
                        peaks.extend(m.GetPeakValue() for m in meters)
                        time.sleep(.02)
                    print("App audio peak",max(peaks,default=0),"samples",len(peaks))
                snap(kind+"-later")
                keys(13)
                snap(kind+"-stopped")
                keys(117)
                time.sleep(.25)
                keys(40)
            raise SystemExit(0)
        if pdf:
            time.sleep(.6)
            snap("pdf-first")
            keys(18,117)
            time.sleep(.2)
            keys(34)
            snap("pdf-next")
            keys(33)
            snap("pdf-back")
            document.write_bytes(b"%PDF-1.7 invalid")
            time.sleep(1)
            snap("pdf-corrupt")
            raise SystemExit(0)
        snap("text")
        if not profile:
            keys(18,117)
            time.sleep(.25)
            keys(36)
            time.sleep(.18)
            keys(16,40)
            snap("selected")
            if extra:
                keys(17,67)
                time.sleep(.3)
                actual = subprocess.check_output(["pwsh","-NoProfile","-Command","Get-Clipboard -Raw"],creationflags=subprocess.CREATE_NO_WINDOW)
                assert actual.decode().splitlines()[:2] == ["// Local preview","pub fn greet() {"]
                keys(35)
                snap("check-end")
                (folder/"alpha.rs").write_bytes(b"")
                time.sleep(1)
                snap("check-empty")
                (folder/"alpha.rs").write_bytes(b"\x00"*1024)
                time.sleep(1)
                snap("check-binary")
                (folder/"alpha.rs").write_bytes(b"let x = 42;\n"*200000)
                time.sleep(1)
                snap("check-truncated")
            keys(117)
            time.sleep(.2)
        measure("text")
        start = time.monotonic()
        keys(40)
        snap("image")
        if profile:
            time.sleep(2)
            gpu["private_peak_first_image"] = max(row[0] for row in samples)
            gpu["seconds_since_selection"] = time.monotonic()-start
            measure("fit")
            ImageGrab.grab(tuple(rect),all_screens=True).save(out/"limit.png")
        keys(18,117)
        time.sleep(.25)
        keys(49)
        snap("actual")
        if not profile:
            if extra:
                image.resize((640,320)).save(folder/"beta.png")
                time.sleep(1)
                snap("check-updated")
                (folder/"beta.png").write_bytes(b"\x89PNG\r\n\x1a\n")
                time.sleep(1)
                snap("check-corrupt")
                image.save(folder/"beta.png")
                time.sleep(1)
            keys(39)
            keys(40)
            time.sleep(.2)
            snap("pan")
            keys(17,16,84)
            time.sleep(.35)
            keys(48)
            snap("light")
            keys(17,16,84)
            time.sleep(.3)
        measure("actual")
        keys(117)
        time.sleep(.2)
        keys(17,16,83)
        time.sleep(.6)
        keys(40)
        snap("split")
        for _ in range(30):
            keys(40)
            time.sleep(.035)
            keys(38)
            time.sleep(.035)
        for _ in range(6):
            keys(17,18,80)
            time.sleep(.15)
        for _ in range(3):
            keys(17,84)
            time.sleep(.45)
            keys(17,9)
            time.sleep(.35)
        time.sleep(2)
        snap("after")
        report=dict(dpi=dpi,samples=len(samples),fields=["private_bytes","threads","handles"],initial=samples[30],peak=list(map(max,zip(*samples))),final=samples[-1])
        if profile:
            measure("after")
            report["gpu"] = gpu
        if not extra:
            (out/("profile.json" if profile else f"{dpi}-samples.json")).write_text(json.dumps(report,indent=2))
    finally:
        if app.poll() is None:
            for handle in [u.GetForegroundWindow(),locals().get("hwnd",0)]:
                if pid(handle)==app.pid:
                    u.PostMessageW(handle,16,0,0)
                    break
            try:
                app.wait(5)
            except subprocess.TimeoutExpired:
                app.terminate()
                app.wait()
    print(app.returncode,json.loads(session.read_text()).get("preview"))
