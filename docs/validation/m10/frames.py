"""Capture GPUI paint times through the Windows private ETW logger."""
import argparse
from datetime import datetime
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


def run(count, seconds, attempts, root):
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
            with launch(base, data, trace=True) as window:
                time.sleep(.85)
                begin = time.time()
                before = window.resources()
                latency = []
                while time.time() < begin + seconds:
                    t = time.perf_counter()
                    window.wheel(1 if (len(latency)//90) % 2 else -1)
                    latency.append((time.perf_counter()-t)*1000)
                    time.sleep(.009)
                end = time.time()
                after = window.resources()
                time.sleep(.3)
            log = (base / "child.log").read_text(errors="replace")
            if "ETW stop=0 lost=0 buffers_lost=0" not in log:
                raise RuntimeError(log[-1200:])
            trace, = base.glob("anova-paint-*/paint.etl*")
            events = read(trace)
            first = next(wall for _, wall, state in events if state in ("Ready", "Enumerating"))
            active = [t for t, wall, _ in events if begin <= wall <= end]
            print("enumerating paints", sum(state == "Enumerating" for _, _, state in events),
                  "ready paints", sum(state == "Ready" for _, _, state in events))
            periods = [(b-a)*1000 for a,b in zip(active,active[1:])]
            assert len(periods) >= seconds * 20, len(periods)
            print("trial", trial, "n", count, "start_ms", round(window.start_ms, 2),
                  "populated_ms", round(1000*(first-start), 2), "paints", len(active),
                  "paint_p50_p95_p99_ms", pct(periods), "max_ms", round(max(periods), 2),
                  "dispatch_ms", pct(latency), "cpu_seconds", round(after["cpu"]-before["cpu"], 2),
                  "end", after, flush=True)
            trace.unlink()
            if pct(periods)[1] >= 33.3:
                raise RuntimeError("Ordinary browsing p95 exceeded 33.3 ms")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--count", type=int, default=10000)
    parser.add_argument("--seconds", type=int, default=10)
    parser.add_argument("--attempts", type=int, default=4)
    parser.add_argument("--root", type=Path)
    args = parser.parse_args()
    run(args.count, args.seconds, args.attempts, args.root)
