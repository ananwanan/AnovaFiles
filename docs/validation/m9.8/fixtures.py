"""Verify known libarchive inputs, py7zr encryption and independent 7-Zip output.
Run in the repository root. No fixture archives or passwords enter the repository.
"""
import argparse
import binascii
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import subprocess
import tempfile
import time
import psutil
import py7zr


def decode(source, output):
    lines = source.read_bytes().splitlines()
    start = next(i for i, line in enumerate(lines) if line.startswith(b"begin ")) + 1
    output.write_bytes(b"".join(binascii.a2b_uu(l) for l in lines[start:lines.index(b"end")]))


def test_binary():
    args = ["cargo", "test", "-p", "anova-fs", "--locked", "--release",
            "--test", "archive_formats", "--message-format=json", "--no-run"]
    result = subprocess.run(args, check=True, stdout=subprocess.PIPE)
    return next(item["executable"] for item in map(json.loads, result.stdout.splitlines())
                if item.get("executable") and item["target"]["name"] == "archive_formats")


def run(root, sources, seven, binary):
    # Reuse the public reference key from the test suite, in memory only.
    text = (sources / "test_read_format_rar_encryption.c").read_text()
    password = re.search(r'password "([^"]+)"', text).group(1)
    rows = []

    def reference(name, data=None):
        if data is None:
            data = subprocess.check_output([seven, "x", "-so", "-y", root / name],
                                           stdin=subprocess.DEVNULL, stderr=subprocess.PIPE)
            state = "clear"
        else:
            state = "encrypted"
        rows.append("\t".join([name, state, hashlib.sha256(data).hexdigest()]))

    for stem in ["rar_windows", "rar5_stored", "rar_binary_data", "rar5_solid", "rar5_compressed"]:
        name = "test_read_format_" + stem + ".rar"
        decode(sources / (name + ".uu"), root / name)
        reference(name)
    for stem in ["test_rar_multivolume_single_file",
                 "test_read_format_rar5_multiarchive_solid"]:
        names = sorted(sources.glob(stem + ".part*.rar.uu"))
        for src in names:
            decode(src, root / src.stem)
        reference(names[0].stem)
        if stem.endswith("single_file"):
            for number, src in enumerate(names):
                shutil.copyfile(root / src.stem, root / f"padded.part{number+1:03d}.rar")
                legacy = "legacy.rar" if not number else f"legacy.r{number-1:02d}"
                shutil.copyfile(root / src.stem, root / legacy)
            for alias in ("padded.part001.rar", "legacy.rar"):
                rows.append(alias + "\t" + rows[-1].split("\t", 1)[1])

    for ver in (4, 5):
        for suffix in ["_encrypted_filenames", "_solid_encrypted", "_solid_encrypted_filenames"]:
            name = f"test_read_format_rar{ver}{suffix}.rar"
            decode(sources / (name + ".uu"), root / name)
            reference(name, b"".join(f"This is from {c}.txt".encode() for c in "abcd"))

    for headers in (False, True):
        name = f"secure-{headers}.7z"
        with py7zr.SevenZipFile(root / name, "w", password=password, header_encryption=headers) as z:
            z.writestr(b"Independent verification", "payload.txt")
        reference(name, b"Independent verification")

    payload = root / "unicode-雪.txt"
    payload.write_bytes(b"Interoperability check")
    subprocess.run([seven, "a", "independent.7z", payload.name], cwd=root,
                   stdout=subprocess.DEVNULL, check=True)
    reference("independent.7z")
    (root / "matrix.tsv").write_text("\n".join(rows), encoding="utf-8")
    args = [binary, "reference_formats", "--ignored", "--exact", "--nocapture"]
    env = dict(os.environ, ANOVA_ARCHIVE_MATRIX=str(root), ANOVA_ARCHIVE_SECRET=password)
    with subprocess.Popen(args, env=env) as child:
        p = psutil.Process(child.pid)
        ws = private = handles = 0
        start = time.monotonic()
        while child.poll() is None:
            if time.monotonic() - start > 120:
                child.kill()
                raise TimeoutError("Archive matrix timeout")
            try:
                mem = p.memory_info()
                ws, private = max(ws, mem.peak_wset), max(private, mem.private)
                handles = max(handles, p.num_handles())
            except psutil.NoSuchProcess:
                break
            time.sleep(.02)
        if child.wait():
            raise RuntimeError("Reference matrix failed")
        print(f"20 ms sampling peak_working_set={ws} private={private} handles={handles}")
    for solid in ("true", "false"):
        path = root / f"roundtrip-{solid}.7z"
        subprocess.run([seven, "t", path], stdout=subprocess.DEVNULL, check=True)
        for name, expected in [("雪.txt", b"Unicode"), ("binary", b"N"*4000)]:
            actual = subprocess.check_output([seven, "x", "-so", path, f"files\\{name}"])
            if actual != expected:
                raise AssertionError(name)
        print(f"{path.name} 7-Zip verification PASS")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("libarchive", type=Path)
    parser.add_argument("seven", type=Path)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--desktop", type=Path, help="Create a new GUI fixture directory, then exit")
    opts = parser.parse_args()
    if opts.desktop:
        opts.desktop.mkdir()
        for stem in ("rar_windows", "rar5_stored"):
            name = f"test_read_format_{stem}.rar"
            decode(opts.libarchive / "libarchive/test" / (name + ".uu"), opts.desktop / name)
        with py7zr.SevenZipFile(opts.desktop / "secret-headers.7z", "w",
                               password=secrets.token_hex(16), header_encryption=True) as z:
            z.writestr(b"Cancel the password request", "payload.txt")
        raise SystemExit(0)
    with tempfile.TemporaryDirectory(prefix="anova-archive-matrix-") as folder:
        run(Path(folder), opts.libarchive.resolve() / "libarchive/test",
            opts.seven.resolve(), opts.binary or test_binary())
