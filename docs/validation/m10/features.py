"""Run from the checkout root with Python 3.11+ and psutil on local NTFS."""
import argparse
import base64
from collections import defaultdict
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

import psutil


def build():
    result = subprocess.run(
        ["cargo", "test", "-p", "anova-fs", "--release", "--locked", "--test",
         "feature_perf", "--no-run", "--message-format=json-render-diagnostics"],
        stdout=subprocess.PIPE, check=True, timeout=3600)
    exe, = [obj["executable"] for obj in map(json.loads, result.stdout.splitlines())
            if obj.get("executable") and obj["target"]["name"] == "feature_perf"]
    return Path(exe)


def run(exe, runs, root):
    scratch = root / "scratch"
    scratch.mkdir()
    data = json.loads(Path(__file__).with_name("archives.json").read_text("utf-8"))
    rar = root / "fixture.rar"
    rar.write_bytes(base64.b64decode(data["rar5_stored"], validate=True))
    if hashlib.sha256(rar.read_bytes()).hexdigest() != (
        "35d75e315d164d2e329afc28f7d844f013271b4fcffd4ddd78efcdd114a383a7"
    ):
        raise ValueError("Unexpected libarchive fixture")
    env = dict(os.environ, ANOVA_FEATURE_RUNS=str(runs), ANOVA_FEATURE_RAR=str(rar),
               TMP=str(scratch), TEMP=str(scratch))
    log = root / "worker.log"
    result = dict(start_utc=datetime.now(timezone.utc).isoformat(),
                  binary_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
                  runs_after_first=runs)
    peak_ws = peak_private = handles = threads = cpu = 0
    started = time.monotonic()
    with log.open("wb") as output, subprocess.Popen(
        [exe, "--ignored", "--exact", "feature_workers", "--nocapture", "--test-threads=1"],
        env=env, stdout=output,
    ) as child:
        try:
            proc = psutil.Process(child.pid)
            while child.poll() is None:
                if time.monotonic() - started > 1800:
                    raise TimeoutError("Worker workload expired")
                try:
                    mem = proc.memory_info()
                    peak_ws = max(peak_ws, mem.peak_wset)
                    peak_private = max(peak_private, mem.private)
                    handles = max(handles, proc.num_handles())
                    threads = max(threads, proc.num_threads())
                    clocks = proc.cpu_times()
                    cpu = clocks.user + clocks.system
                except psutil.NoSuchProcess:
                    break
                time.sleep(.02)
        finally:
            if child.poll() is None:
                child.kill()
        if child.wait():
            raise RuntimeError(log.read_text("utf-8")[-1000:])
    result.update(wall_s=round(time.monotonic()-started, 3), cpu_s=round(cpu, 3),
                  peak_ws=peak_ws, peak_private=peak_private,
                  peak_handles=handles, peak_threads=threads)
    if any(scratch.iterdir()):
        raise RuntimeError("Temporary files remained after exit")
    samples = defaultdict(list)
    for line in log.read_text("utf-8").splitlines():
        if line.startswith("measure "):
            _, name, duration = line.split()
            samples[name].append(int(duration))
    if len(samples) != 25 or any(len(t) != runs + 1 for t in samples.values()):
        raise ValueError(f"Missing observations in {list(samples)}")
    result["summary_ns"] = {}
    for key, values in samples.items():
        ordered = sorted(values[1:])
        row = {"first": values[0]}
        for p in (50, 95, 99):
            row[f"p{p}"] = ordered[math.ceil(runs*p/100)-1]
        result["summary_ns"][key] = row
    result["samples_ns"] = samples
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=100)
    options = parser.parse_args()
    if not 1 <= options.runs <= 500:
        parser.error("Expected 1 to 500 repetitions")
    binary = build()
    with tempfile.TemporaryDirectory(prefix="anova-features-") as directory:
        root = Path(directory)
        exe = root / "features.exe"
        shutil.copy2(binary, exe)
        output = run(exe, options.runs, root)
    print(json.dumps(output, separators=(",", ":")))
