"""Run the release catalog test on temporary, freshly written ZIP files."""
import os
import subprocess
import tempfile
import zipfile
from pathlib import Path

with tempfile.TemporaryDirectory() as folder:
    for count in (100, 1000, 10000, 30000, 32768, 32769):
        with zipfile.ZipFile(Path(folder) / str(count), "w") as archive:
            for i in range(count):
                archive.writestr(f"group{i%100:02}/item{i:05}.txt", b"")
    subprocess.run(["cargo", "test", "--release", "--locked", "-p", "anova-fs",
                    "--lib", "catalog_scale", "--", "--ignored", "--nocapture"],
                   check=True, env=dict(os.environ, ANOVA_ZIP_SCALE=folder))
