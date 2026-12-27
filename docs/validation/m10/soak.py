"""Timed GPUI navigation soak. Companion I/O scenarios are run by mixed_io.ps1.
Runs against one dedicated child. Window messages always target its HWND.
"""
import argparse
from collections import Counter
import ctypes
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import random
import shutil
import sqlite3
import tempfile
import time
from contextlib import closing
import zipfile

import psutil

from native import launch, profile, u, pct


def verify(tree):
    return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in tree.iterdir()}


def run(args):
    rng = random.Random(args.seed)
    print("seed", args.seed, "requested_s", args.seconds, "sha256",
          hashlib.sha256(args.exe.read_bytes()).hexdigest(), flush=True)
    with tempfile.TemporaryDirectory(prefix="anova-timed-") as tmp:
        base = Path(tmp)
        # A copied binary also keeps subsequent cargo builds independent of the run.
        exe = Path(shutil.copyfile(args.exe, base / "trial.exe"))
        data, tree, other = [base / d for d in ("profile", "Files", "More")]
        for folder in tree, other:
            folder.mkdir()
            for i in range(220):
                (folder / f"{i:03}-資料.txt").write_text(f"Content {i}\n"*100)
        with zipfile.ZipFile(tree / "sample.zip", "w") as z:
            z.writestr("sample.txt", "preview")
        before = [verify(tree), verify(other)]
        profile(data, [tree, other], preview=True)
        with launch(base, data, binary=exe) as app:
            time.sleep(1)
            print("start UTC", datetime.now(timezone.utc).isoformat(), flush=True)
            start = time.perf_counter()
            deadlines = [i for i in (300, 1800, 7200, 28800) if i < args.seconds] + [args.seconds]
            counts, latency, samples = Counter(), [], []
            next_sample = next_log = previous = longest_gap = 0
            psutil.cpu_percent()
            while deadlines:
                elapsed = time.perf_counter() - start
                longest_gap = max(longest_gap, elapsed - previous)
                previous = elapsed
                if elapsed >= next_sample:
                    samples.append(app.resources())
                    next_sample += 5
                if elapsed >= next_log or elapsed >= deadlines[0]:
                    print("elapsed", round(elapsed, 2), "dpi", app.dpi, "system_cpu_pct",
                          psutil.cpu_percent(), json.dumps(samples[-1]), flush=True)
                    next_log = elapsed + 60
                if elapsed >= deadlines[0]:
                    check = deadlines.pop(0)
                    assert len(latency) and app.child.poll() is None
                    assert before == [verify(tree), verify(other)]
                    print("checkpoint", check, "actual", round(elapsed, 3), "actions",
                          dict(counts), "dispatch_ms", pct(latency), "max_ms", round(max(latency), 3),
                          "max_iteration_s", round(longest_gap, 3),
                          "peak", {k:max(row[k] for row in samples) for k in samples[0]}, flush=True)
                    continue
                # These keys are nonmutating. No clipboard, Shell Open or global keystrokes.
                action = rng.choice(["scroll", "move", "refresh", "switch", "resize",
                                     "preview", "sort", "watch", "page", "scroll"])
                counts[action] += 1
                t = time.perf_counter()
                app.send()
                latency.append((time.perf_counter()-t)*1000)
                if action == "scroll":
                    app.wheel(rng.choice([-1, 1]))
                elif action == "move":
                    app.local_key(rng.choice([38, 40]))
                elif action == "page":
                    app.local_key(rng.choice([33, 34, 35, 36]))
                elif action == "refresh":
                    app.local_key(116)
                elif action == "preview":
                    for code in (117, 40, 32, 27, 40):
                        app.local_key(code)
                elif action == "resize":
                    width, height = rng.choice([(930, 620), (1080, 680), (1160, 720)])
                    if not u.SetWindowPos(app.hwnd, 0, 0, 0, width, height, 0x16):
                        raise OSError("Resize failed")
                elif action == "switch":
                    app.click(rng.choice([60, 185]), 19)
                elif action == "sort":
                    app.click(261, 191)
                elif action == "watch":
                    change = tree / "watch.tmp"
                    with change.open("xb") as f:
                        f.write(b"test")
                    change.unlink()
                time.sleep(.25)
            for row in samples:
                if row["gdi"] >= 9000 or row["user"] >= 9000:
                    raise RuntimeError("GUI resources near exhaustion")
        disk = json.loads((data / "session.json").read_text(encoding="utf-8"))
        assert disk["version"] == 1 and len(disk["tabs"]) == 2
        for db in data.rglob("*.db"):
            with closing(sqlite3.connect(f"{db.as_uri()}?mode=ro", uri=True)) as connection:
                assert connection.execute("pragma integrity_check").fetchone() == ("ok",)
        assert before == [verify(tree), verify(other)]
    assert not base.exists()
    print("end UTC", datetime.now(timezone.utc).isoformat())
    print("PASS verified shutdown, file hashes and fixture cleanup")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--seconds", type=int, choices=(15, 300, 1800, 7200, 28800), required=True)
    parser.add_argument("--seed", type=int, default=102027)
    parser.add_argument("--exe", type=Path, default=Path("target/release/anova-app.exe"))
    args = parser.parse_args()
    # Block automatic system sleep for this test thread. Allow display sleep
    # and explicit user sleep, and leave the machine's power plan unchanged.
    state = ctypes.windll.kernel32.SetThreadExecutionState
    state.argtypes = [ctypes.c_uint32]
    state.restype = ctypes.c_uint32
    if not state(0x80000001):
        raise ctypes.WinError()
    try:
        run(args)
    finally:
        state(0x80000000)
