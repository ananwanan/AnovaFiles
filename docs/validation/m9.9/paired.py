"""Compare two revisions in alternating order against one real NTFS tree."""
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile
import zipfile


def build(revision, folder):
    folder.mkdir()
    sha = subprocess.check_output(["git", "rev-parse", "--verify", revision + "^{commit}"],
                                  text=True).strip()
    print(folder.name, sha, flush=True)
    archive = folder / "tree.zip"
    subprocess.run(["git", "archive", "--format=zip", "-o", archive, sha], check=True)
    with zipfile.ZipFile(archive) as source:
        source.extractall(folder)
    scale = folder / "crates/anova-fs/src/index/tests/scale.rs"
    with scale.open("a", encoding="utf-8") as src:
        src.write("\n" + Path(__file__).with_name("paired.rs").read_text(encoding="utf-8"))
    # Use the snapshot's own target directory. A shared Cargo target can
    # consider two snapshots of the same package fresh at the same time.
    cmd = ["cargo", "test", "--lib", "-p", "anova-fs", "--release", "--locked",
           "--no-run", "--message-format=json", "--target-dir", str(folder / "target")]
    output = subprocess.run(cmd, cwd=folder, stdout=subprocess.PIPE,
                            env=dict(os.environ, ANOVA_PROBE_REVISION=sha))
    binary = None
    for row in map(json.loads, output.stdout.splitlines()):
        if row.get("message"):
            print(row["message"]["rendered"])
        if row.get("executable") and row["target"]["name"] == "anova_fs":
            binary = row["executable"]
    output.check_returncode()
    exe = shutil.copyfile(binary, folder / "run.exe")
    digest = hashlib.sha256(exe.read_bytes()).hexdigest()
    print(folder.name, "binary", digest, flush=True)
    return exe, sha, digest


def run(old, new, pairs):
    with (tempfile.TemporaryDirectory(dir="target", prefix="compare-") as src,
          tempfile.TemporaryDirectory(prefix="anova-paired-") as tmp):
        paths = Path(src).resolve()
        bins = {key: build(rev, paths / key) for key, rev in [("before", old), ("after", new)]}
        if bins["before"][2] == bins["after"][2]:
            raise RuntimeError("Unexpected reuse of the baseline executable")
        root = Path(tmp)

        def create(i):
            folder = root / f"{i:03}"
            folder.mkdir()
            for j in range(1000):
                with (folder / f"{j:04}.dat").open("xb") as file:
                    file.truncate((i * 1000 + j) % 4096 if j % 3 else 0)

        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            list(pool.map(create, range(100)))
        env = dict(os.environ, ANOVA_PAIRED_ROOT=str(root))
        samples = {key: [] for key in bins}
        fingerprint = None
        print("100000 files / 100 folders / 135012972 logical bytes")
        print("milliseconds: usage enumeration aggregation initial_index rebuild_index", flush=True)
        for i in range(pairs):
            for key in (reversed(bins) if i % 2 else bins):
                exe, revision, _ = bins[key]
                out = subprocess.check_output([exe, "paired_scan", "--ignored", "--nocapture"],
                                              env=env, encoding="utf-8")
                if "1 passed" not in out or f"revision {revision}" not in out:
                    raise RuntimeError("Test or revision check failed")
                data = out.split("PAIR ")[1].splitlines()[0].split()
                fingerprint = fingerprint or data[-1]
                if data[-1] != fingerprint:
                    raise RuntimeError("Row identity or metadata mismatch")
                print(i + 1, key, *data, flush=True)
                samples[key].append(list(map(float, data[:-1])))
        for key, rows in samples.items():
            print("median", key, *[round(statistics.median(col), 3) for col in zip(*rows)])


if __name__ == "__main__":
    run(sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 3)
