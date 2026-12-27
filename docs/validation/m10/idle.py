"""Measure a settled, visible Release child in a private Windows profile."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import tempfile
import time

from native import launch, profile


def run(binary, seconds):
    print("exe SHA-256", hashlib.sha256(binary.read_bytes()).hexdigest(), flush=True)
    with tempfile.TemporaryDirectory(prefix="anova-idle-") as tmp:
        base = Path(tmp)
        tree, data = base / "Files", base / "Settings"
        tree.mkdir()
        for i in range(100):
            (tree / f"Document-{i:05}.txt").write_bytes(b"text")
        profile(data, [tree])
        with launch(base, data, binary=binary) as app:
            print("startup HWND ms", round(app.start_ms, 3), flush=True)
            time.sleep(10)
            start = time.perf_counter()
            rows = []
            while True:
                app.send()
                rows.append(app.resources())
                elapsed = time.perf_counter() - start
                print(round(elapsed, 2), json.dumps(rows[-1]), flush=True)
                if elapsed >= seconds:
                    break
                time.sleep(min(seconds-elapsed, 5))
            cpu = (rows[-1]["cpu"] - rows[0]["cpu"]) / elapsed
            print("logical CPUs", os.cpu_count(), "one_core_pct", round(cpu*100, 3),
                  "system_pct", round(cpu*100/os.cpu_count(), 3), flush=True)
        assert len(list(tree.iterdir())) == 100
        assert all(p.read_bytes() == b"text" for p in tree.iterdir())
    assert not base.exists()
    print("PASS idle sampling, shutdown and cleanup")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, default=Path("target/release/anova-app.exe"))
    parser.add_argument("--seconds", type=int, default=60, choices=[30, 60, 120, 300])
    options = parser.parse_args()
    run(options.exe, options.seconds)
