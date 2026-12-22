"""Desktop fixture. Run at repository root after the Release build."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

source = Path(os.environ["ANOVA_ARCHIVE_FIXTURES"])
with tempfile.TemporaryDirectory(prefix="anova-archive-ui-") as d:
    root = Path(d)
    folder = root / "Samples"
    folder.mkdir()
    main = folder / "A.txt"
    main.write_bytes(b"Verified AnovaFiles archive member")
    for old, new in [("test_read_format_rar5_stored.rar", "B.rar"),
                     ("test_read_format_rar_windows.rar", "C.rar")]:
        shutil.copyfile(source / old, folder / new)
    if (source / "secret-headers.7z").exists():
        shutil.copyfile(source / "secret-headers.7z", folder / "D.7z")
    data = root / "settings"
    data.mkdir()
    pane = dict(paths=[list(map(ord, str(folder)))], cursor=0, column=0,
                descending=False, hidden=False, query="")
    tabs = [dict(side=0, ratio=.5, panes=[pane])]
    (data / "session.json").write_text(json.dumps(dict(
        version=1, light=False, active=0, tabs=tabs)))
    with subprocess.Popen(["target/release/anova-app.exe"],
                          env=dict(os.environ, ANOVA_DATA_DIR=str(data))) as app:
        print("Release GUI fixture running", flush=True)
        assert app.wait(timeout=550) == 0
    archive = folder / "A.txt.7z"
    assert archive.read_bytes().startswith(b"7z")
    assert (folder / "A.txt.7z.extracted/A.txt").read_bytes() == main.read_bytes()
    print("Verified 7z creation and extraction")
    print((data / "tasks.json").read_text())
