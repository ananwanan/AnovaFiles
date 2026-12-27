"""Run from the checkout root on NTFS, with Python 3.11+ and psutil."""
import argparse
import json
import os
import subprocess
import sys
import time

import psutil

parser = argparse.ArgumentParser()
parser.add_argument("--max", type=int, default=1000000)
parser.add_argument("--desktop", action="store_true")
args = parser.parse_args()
build = subprocess.run(["cargo", "test", "--release", "-p", "anova-fs", "--test", "browser_scale",
                        "--locked", "--no-run", "--message-format=json-render-diagnostics"],
                       check=True, capture_output=False, stdout=subprocess.PIPE)
exe, = [r["executable"] for r in map(json.loads, build.stdout.splitlines()) if r.get("executable")]
env = dict(os.environ, ANOVA_BROWSE_MAX=str(args.max))
if args.desktop:
    env["ANOVA_BROWSE_DESKTOP"] = sys.executable
else:
    env.pop("ANOVA_BROWSE_DESKTOP", None)
start = time.monotonic()
with subprocess.Popen([exe, "--ignored", "--exact", "browser_scale", "--nocapture"], env=env) as child:
    proc = psutil.Process(child.pid)
    peak_ws = peak_private = cpu = 0
    while child.poll() is None:
        try:
            mem = proc.memory_info()
            peak_ws = max(peak_ws, mem.peak_wset)
            peak_private = max(peak_private, mem.private)
            clocks = proc.cpu_times()
            cpu = clocks.system + clocks.user
        except psutil.NoSuchProcess:
            break
        if time.monotonic() - start > 10800:
            child.kill()
            raise TimeoutError("Browser scale watchdog expired")
        time.sleep(.1)
    if child.wait():
        raise RuntimeError("Browser benchmark failed")
print("wall_s", round(time.monotonic()-start, 3), "cpu_s", round(cpu, 3), "peak_ws", peak_ws,
      "peak_private", peak_private)
