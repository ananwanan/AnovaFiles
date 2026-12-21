"""Run from the workspace root with Python and psutil on disposable NTFS space."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time

import psutil


def binary():
    result = subprocess.run(
        ["cargo", "test", "--release", "-p", "anova-fs", "--lib", "--locked",
         "--no-run", "--message-format=json"], capture_output=True, text=True,
        encoding="utf-8", errors="replace")
    if result.returncode:
        print(result.stderr)
        for line in result.stdout.splitlines():
            if message := json.loads(line).get("message"):
                print(message["rendered"])
        sys.exit(result.returncode)
    return next(item["executable"] for item in map(json.loads, result.stdout.splitlines())
                if item.get("executable") and item["target"]["name"] == "anova_fs")


def run(exe, case, count):
    command = [exe, f"index::tests::scale::{case}", "--ignored", "--exact", "--nocapture"]
    env = dict(os.environ, ANOVA_INDEX_FILES=str(count))
    with subprocess.Popen(command, env=env, stdout=subprocess.PIPE,
                          encoding="utf-8", errors="replace") as trial:
        p = psutil.Process(trial.pid)
        peak = dict(working_set=0, private=0, threads=0, handles=0)
        start = time.monotonic()
        while trial.poll() is None:
            try:
                mem = p.memory_info()
                peak["working_set"] = max(peak["working_set"], mem.peak_wset)
                peak["private"] = max(peak["private"], mem.private)
                peak["threads"] = max(peak["threads"], p.num_threads())
                peak["handles"] = max(peak["handles"], p.num_handles())
            except psutil.NoSuchProcess:
                break
            time.sleep(.10)
        output = trial.communicate()[0]
        print(output)
        if trial.returncode or "1 passed" not in output:
            raise RuntimeError("Missing successful trial")
        print("100 ms process sampling", peak, "wall_s", round(time.monotonic()-start, 3), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("counts", nargs="*", type=int, default=[10000,100000,1000000])
    args = parser.parse_args()
    executable = binary()
    run(executable, "synthetic_trigram", 0)
    for size in args.counts:
        run(executable, "real_scale", size)
