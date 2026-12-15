import ctypes as c
import json, os, re, subprocess, sys, threading, time
from pathlib import Path
import psutil

root=Path(sys.argv[1])
count=int(sys.argv[2])
out=Path(__file__).parent
env=dict(os.environ,M7_ROOT=str(root),M7_COUNT=str(count))
env.pop("ANOVA_EVERYTHING",None)
test=Path("target/m7-test-path").read_text().strip()
child=subprocess.Popen([test,"measure_search","--ignored","--nocapture"],env=env,stdout=subprocess.PIPE,text=True)
proc=psutil.Process(child.pid)
def sample():
    with proc.oneshot():
        cpu=proc.cpu_times()
        return [time.monotonic(),proc.memory_info().private,proc.num_threads(),proc.num_handles(),cpu.user+cpu.system]
samples=[]
def monitor():
    while child.poll() is None:
        try:
            samples.append(sample())
        except psutil.Error:
            return
        time.sleep(.003)
threading.Thread(target=monitor,daemon=True).start()
result={"entries":count,"sample_fields":["monotonic_s","private_bytes","threads","handles","cpu_s"],"retention":{}}
for line in child.stdout:
    print(line.strip(),flush=True)
    if not line.startswith("M7 "):
        continue
    args=line.split()
    if args[1]=="begin":
        before=sample()
    elif args[1]=="full":
        after=sample()
        result.update(zip(["first_ms","total_ms","entries_s","hits","accounted_bytes"],map(float,args[2:])))
        result["cpu_percent_one_core"]=100*(after[-1]-before[-1])/(after[0]-before[0])
    elif args[1]=="cycle":
        result["retention"][args[2]]=sample()
    elif args[1]=="cancel":
        result["cancel_to_empty_completion_ms"]=float(args[2])
assert child.wait()==0
result["peak_private_threads_handles"]=[max(x[i] for x in samples) for i in (1,2,3)]
file=out/f"{count}.json"
file.write_text(json.dumps(result,indent=2)+"\n",newline="\n")

# Use a small initial directory, then submit the absolute fixture root.
u=c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
base=root.parent
session=base/"AnovaFiles/session.json"
session.parent.mkdir(exist_ok=True)
pane=dict(paths=[list(map(ord,str(base)))],cursor=0,column=0,descending=False,hidden=False,query="")
session.write_text(json.dumps(dict(version=1,light=False,active=0,tabs=[dict(side=0,ratio=.5,panes=[pane])])))
trace=base/"trace.txt"
with trace.open("w") as log:
    app=subprocess.Popen(["target/release/anova-app.exe"],env=dict(env,LOCALAPPDATA=str(base),ANOVA_RESOURCE_TRACE="1"),stderr=log,stdout=log)
    def own(hwnd):
        pid=c.c_ulong()
        u.GetWindowThreadProcessId(hwnd,c.byref(pid))
        return pid.value==app.pid
    handles=[]
    @c.WINFUNCTYPE(c.c_bool,c.c_void_p,c.c_void_p)
    def collect(hwnd,_):
        if own(hwnd) and u.IsWindowVisible(hwnd):
            handles.append(hwnd)
        return True
    try:
        time.sleep(2)
        deadline=time.monotonic()+25
        while not handles and app.poll() is None and time.monotonic()<deadline:
            u.EnumWindows(collect,0)
            time.sleep(.25)
        if handles and not own(u.GetForegroundWindow()):
            u.keybd_event(18,0,0,0)
            u.keybd_event(18,0,2,0)
            u.SetForegroundWindow(handles[0])
            time.sleep(.5)
        h=u.GetForegroundWindow()
        assert own(h)
        dpi=u.GetDpiForWindow(h)
        def keys(*codes):
            assert own(u.GetForegroundWindow())
            for key in codes:
                u.keybd_event(key,0,0,0)
            for key in reversed(codes):
                u.keybd_event(key,0,2,0)
        def click(x,y):
            pos=round(x*dpi/96)+(round(y*dpi/96)<<16)
            for msg,flags in [(512,0),(513,1),(514,0)]:
                u.SendMessageW(h,msg,flags,pos)
                time.sleep(.04)
        keys(17,16,70)
        time.sleep(.4)
        for ch in "hit":
            u.SendMessageW(h,0x102,ord(ch),1)
        click(580,64)
        for ch in str(root):
            u.SendMessageW(h,0x102,ord(ch),1)
        time.sleep(.4)
        click(1055,64)
        time.sleep(4)
    finally:
        for hwnd in handles:
            if own(hwnd):
                u.PostMessageW(hwnd,16,0,0)
        try:
            app.wait(6)
        except subprocess.TimeoutExpired:
            app.kill()
            app.wait()
        assert app.returncode==0
frames=[]
for line in trace.read_text(errors="replace").splitlines():
    match=re.search(r"render_us=(\d+) ready=\[(None|Some\(\d+\))\]",line)
    if match:
        frames.append((int(match[1]),match[2]))
end=next(i for i,(_,state) in enumerate(frames) if state==f"Some({count//25})")
start=end
while start and frames[start-1][1]=="None":
    start-=1
intervals=sorted((frames[i][0]-frames[i-1][0])/1000 for i in range(start+1,end+1))
result["render_intervals_ms"]=intervals
if intervals:
    result["render_p50_p95_p99_ms"]=[intervals[round((len(intervals)-1)*q)] for q in (.5,.95,.99)]
file.write_text(json.dumps(result,indent=2)+"\n",newline="\n")
print(result["entries"],"render intervals",len(intervals),flush=True)
