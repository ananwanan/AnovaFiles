"""Run the M10.4 publication campaign on temporary local NTFS fixtures."""
import argparse
import binascii
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile


def rar(sources: Path, output: Path, stem: str, digest: str):
    lines = (sources / f"test_read_format_{stem}.rar.uu").read_bytes().splitlines()
    start = next(i for i, line in enumerate(lines) if line.startswith(b"begin ")) + 1
    data = b"".join(binascii.a2b_uu(line) for line in lines[start:lines.index(b"end")])
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"Unexpected {stem} fixture")
    (output / (stem + ".rar")).write_bytes(data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("libarchive", type=Path)
    parser.add_argument("--rounds", default=32, type=int)
    args = parser.parse_args()
    if not 1 <= args.rounds <= 256:
        parser.error("Expected 1–256 rounds")
    sources = args.libarchive.resolve() / "libarchive/test"
    with tempfile.TemporaryDirectory(prefix="anova-archive-races-") as folder:
        rar(sources, Path(folder), "rar_windows",
            "8d689455e9ecd92c19426604e2360b5ef8eb023890fe46aabbe2864260b70fc9")
        rar(sources, Path(folder), "rar5_stored",
            "35d75e315d164d2e329afc28f7d844f013271b4fcffd4ddd78efcdd114a383a7")
        subprocess.run(
            ["cargo", "test", "-p", "anova-fs", "--release", "--locked", "--lib",
             "operations::zip_job::safety::", "--", "--include-ignored", "--nocapture",
             "--test-threads=1"],
            check=True, timeout=1800,
            env=dict(os.environ, ANOVA_RACE_RAR=folder, ANOVA_RACE_ROUNDS=str(args.rounds)),
        )
