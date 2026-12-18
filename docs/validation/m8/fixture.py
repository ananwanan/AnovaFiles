"""Rebuild the tiny, non-executable directory probe fixture."""
from pathlib import Path
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

with ZipFile(Path(__file__).with_name("catalog.zip"), "w") as archive:
    for i, name in enumerate(["a/same.txt", "a/same.txt", "雪/京.txt", "empty/"]):
        entry = ZipInfo(name)
        entry.create_system = 0
        entry.compress_type = ZIP_DEFLATED if i == 1 else 0
        archive.writestr(entry, b"" if i == 3 else bytes([65+i]) * (i+1))
    archive.comment = b"fixture"
