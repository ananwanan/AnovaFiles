"""Isolated, attended screen reader fixture. No modification of Narrator settings."""
import tempfile
import time
from pathlib import Path

from native import launch, profile

with tempfile.TemporaryDirectory(prefix="anova-reader-") as tmp:
    root = Path(tmp)
    tree, data = root / "Reports", root / "Settings"
    tree.mkdir()
    names = ["Alpha.txt", "Bravo.txt", "Charlie.txt"]
    for name in names:
        (tree / name).write_text(name)
    profile(data, [tree])
    with launch(root, data) as app:
        print("Reader fixture", app.child.pid, "HWND", app.hwnd, "DPI", app.dpi, flush=True)
        print("Focus Files with F6. Try Home, Down, End, Tab, Shift+Tab. Close with Alt+F4.")
        deadline = time.monotonic() + 600
        while time.monotonic() < deadline and app.child.poll() is None:
            time.sleep(.5)
        if app.child.poll() is None:
            raise TimeoutError("Attended screen reader test expired")
    assert {p.name:p.read_text() for p in tree.iterdir()} == {n:n for n in names}
assert not root.exists()
print("PASS reader fixture exit and cleanup. Check speech separately.")
