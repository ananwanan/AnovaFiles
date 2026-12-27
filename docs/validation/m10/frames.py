"""Capture GPUI paint times through the Windows private ETW logger."""
import argparse
from datetime import datetime
import os
from pathlib import Path
import subprocess
import tempfile
import time
import xml.etree.ElementTree as ET

from native import launch, pct, profile

provider = "72616a68-2a17-48c6-8390-9b570a8aaab7"


def read(trace):
    xml = trace.with_suffix(".xml")
    subprocess.run(["tracerpt", trace, "-of", "XML", "-o", xml, "-y"],
                   check=True, timeout=60, stdout=subprocess.DEVNULL)
    events = []
    for _, element in ET.iterparse(xml, events=["end"]):
        if not element.tag.endswith("}Event"):
            continue
        system = element.find("{*}System")
        if system is None or provider not in system.find("{*}Provider").get("Guid", "").lower():
            continue
        timestamp = system.find("{*}TimeCreated").get("SystemTime")
        state, ns = "".join(element.itertext()).strip().split()[-2:]
        events.append((datetime.fromisoformat(timestamp).timestamp(), int(ns)/1e9, state))
        element.clear()
    if not events:
        raise RuntimeError("No private ETW events decoded")
    return sorted(events)


def run(count, seconds, attempts, root, binary):
    with tempfile.TemporaryDirectory(prefix="anova-frames-") as tmp:
        base = Path(tmp)
        tree, data = base / "Data", base / "Settings"
        if root is None:
            tree.mkdir()
            for i in range(count):
                (tree / f"Record-{i:07}.txt").touch()
        else:
            tree = root
            count = sum(1 for _ in tree.iterdir())
        for trial in range(attempts):
            profile(data, [tree])
            start = time.time()
            with launch(base, data, trace=True, binary=binary) as window:
                time.sleep(.85)
                begin = time.time()
                before = window.resources()
                latency = []
                mark = time.perf_counter()
                while time.perf_counter() - mark < seconds:
                    t = time.perf_counter()
                    window.wheel(1 if (len(latency)//90) % 2 else -1)
                    latency.append((time.perf_counter()-t)*1000)
                    time.sleep(.009)
                end = time.time()
                duration = time.perf_counter() - mark
                after = window.resources()
                time.sleep(.3)
            log = (base / "child.log").read_text(errors="replace")
            if "ETW stop=0 lost=0 buffers_lost=0" not in log:
                raise RuntimeError(log[-1200:])
            trace, = base.glob("anova-paint-*/paint.etl*")
            events = read(trace)
            first = next(wall for _, wall, state in events if state in ("Ready", "Enumerating"))
            ready = next((wall for _, wall, state in events if state == "Ready"), None)
            active = [t for t, wall, _ in events if begin <= wall <= end]
            print("enumerating paints", sum(state == "Enumerating" for _, _, state in events),
                  "ready paints", sum(state == "Ready" for _, _, state in events))
            periods = [(b-a)*1000 for a,b in zip(active,active[1:])]
            assert len(periods) >= seconds * 20, len(periods)
            # Reject clock discontinuities instead of clipping apparent stalls.
            span = active[-1] - active[0]
            if abs(end - begin - duration) > .1 or span > duration + .1:
                raise RuntimeError(f"Clock mismatch: ETW {span}s, monotonic {duration}s, wall {end-begin}s")
            print("trial", trial, "n", count, "start_ms", round(window.start_ms, 2),
                  "scroll_s", round(duration, 3), "etw_span_s", round(span, 3),
                  "populated_ms", round(1000*(first-start), 2), "paints", len(active),
                  "ready_ms", None if ready is None else round(1000*(ready-start), 2),
                  "paint_p50_p95_p99_ms", pct(periods), "max_ms", round(max(periods), 2),
                  "dispatch_ms", pct(latency), "cpu_seconds", round(after["cpu"]-before["cpu"], 2),
                  "end", after, flush=True)
            trace.unlink()
            if not ready:
                raise RuntimeError("Full projection did not paint before the end of the trial")
            if pct(periods)[1] >= 33.3:
                raise RuntimeError("Ordinary browsing p95 exceeded 33.3 ms")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--count", type=int, default=10000)
    parser.add_argument("--seconds", type=int, default=10)
    parser.add_argument("--attempts", type=int, default=4)
    parser.add_argument("--root", type=Path)
    args = parser.parse_args()
    if previous := os.getenv("ANOVA_BROWSER_BASELINE"):
        print("Before", previous, flush=True)
        try:
            run(args.count, args.seconds, args.attempts, args.root, previous)
        except RuntimeError as error:
            print("Baseline FAIL", error, flush=True)
    print("Candidate", flush=True)
    run(args.count, args.seconds, args.attempts, args.root, "target/release/anova-app.exe")
