"""Run from the workspace root on Windows x64 with Pillow and psutil."""
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time
from PIL import Image
import psutil

build = subprocess.check_output(["cargo","test","-p","anova-fs","--release","--locked","--test","local","--no-run","--message-format=json"])
exe = next(item["executable"] for item in map(json.loads,build.splitlines()) if item.get("executable") and item["target"]["name"]=="local")
with tempfile.TemporaryDirectory() as temp:
    path = Path(temp)/"limit.png"
    Image.new("RGBA",(8000,4000),(24,60,96,255)).save(path)
    p = subprocess.Popen([exe,"profile_preview_decode","--ignored","--nocapture"], env=dict(os.environ,M6_SAMPLE_PNG=str(path)))
    proc = psutil.Process(p.pid)
    samples = []
    while p.poll() is None:
        try:
            samples.append((time.monotonic(),proc.memory_info().private))
        except psutil.Error:
            break
        time.sleep(.002)
    assert p.wait()==0
    def phase(offset):
        return statistics.median(value for t,value in samples if offset <= samples[-1][0]-t <= offset+.1)
    print("Encoded bytes",path.stat().st_size,"samples",len(samples))
    print("Private bytes: baseline, peak, ready, dropped")
    print(statistics.median(value for t,value in samples if .1<t-samples[0][0]<.2), max(value for t,value in samples),phase(.4),phase(.1))
