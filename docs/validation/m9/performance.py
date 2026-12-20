"""Run each opt-in tools workload in a fresh Release test process."""
from pathlib import Path
import subprocess
import time

import psutil


def run(name):
    cmd = ["cargo", "test", "--release", "--locked", "-p", "anova-fs",
           "--test", "tools", name, "--", "--exact", "--ignored", "--nocapture"]
    print(" ".join(cmd), flush=True)
    with subprocess.Popen(cmd) as process:
        root = psutil.Process(process.pid)
        peak = handles = samples = 0
        while process.poll() is None:
            try:
                for p in root.children(recursive=True):
                    if p.name().lower().startswith("tools-"):
                        peak = max(peak, p.memory_info().peak_wset)
                        handles = max(handles, p.num_handles())
                        samples += 1
            except psutil.NoSuchProcess:
                pass
            time.sleep(.05)
        assert process.returncode == 0
        print(name, "sampled peak working set bytes", peak, "max handles",
              handles, "samples", samples, flush=True)


if __name__ == "__main__":
    assert Path("Cargo.lock").exists()
    for test in ["ntfs_storage_matrix", "advanced_scale", "stage_metrics",
                 "wide_storage_and_cancel"]:
        run(test)
