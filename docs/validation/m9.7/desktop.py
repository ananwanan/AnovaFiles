"""Run from the repo root on an unlocked Windows desktop. Never invoke a verb."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

u = c.windll.user32
u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
u.GetForegroundWindow.restype = w.HWND
u.GetSubMenu.restype = w.HMENU
u.GetMenuItemCount.argtypes = [w.HMENU]
u.GetMenuStringW.argtypes = [w.HMENU, w.UINT, w.LPWSTR, c.c_int, w.UINT]
u.GetMenuItemRect.argtypes = [w.HWND, w.HMENU, w.UINT, c.POINTER(w.RECT)]


class Menu(c.Structure):
    _fields_ = [('cb', w.DWORD), ('rect', w.RECT), ('menu', w.HMENU),
                ('window', w.HWND), ('flags', w.DWORD)]


def pane(folder):
    return dict(paths=[list(map(ord, str(folder)))], cursor=0, column=0,
                descending=False, hidden=False, query="")


def owner(hwnd):
    pid = w.DWORD()
    u.GetWindowThreadProcessId(hwnd, c.byref(pid))
    return pid.value


def wait(predicate, label, timeout=12):
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        value = predicate()
        if value:
            return value
        time.sleep(.04)
    raise TimeoutError(label)


def check_localized_selection(hwnd, language, folder, target):
    inspector = Path(__file__).resolve().parents[1] / "m10" / "inspect.ps1"
    client = subprocess.run(["pwsh", "-NoProfile", "-File", inspector, str(hwnd)],
                            input="read\n", text=True, encoding="utf-8", stdout=subprocess.PIPE,
                            check=True, timeout=15, creationflags=subprocess.CREATE_NO_WINDOW)
    controls = json.loads(client.stdout)
    address, files, selected = (("地址", "右侧文件", "已选中") if language == "zh-CN"
                                else ("Address", "Right files", "Selected"))
    fields = {r["id"]: r for r in controls}
    assert fields["AnovaRegion1"]["name"] == address, controls
    assert fields["AnovaRegion1"]["status"] == str(folder), controls
    assert fields["AnovaRegion3"]["name"].startswith(files), controls
    rows = [r for r in controls if r["role"] == "ControlType.ListItem"]
    assert {r["name"] for r in rows} == {"Copy", "item.txt"}, rows
    expected = {"background": [], "folder": ["Copy"], "file": ["item.txt"]}[target]
    assert [r["name"] for r in rows if r["status"] == selected] == expected, rows
    print("PASS", language, address, files, target, expected, flush=True)


def check(light, language=None):
    with tempfile.TemporaryDirectory(prefix='anova-menu-') as tmp:
        root = Path(tmp)
        left, right = root / 'Left', root / 'Right'
        for folder in [left, right]:
            folder.mkdir()
            (folder / 'item.txt').write_bytes(b'fixture')
        # A real folder named like a command must keep its original name in both languages.
        (right / 'Copy').mkdir()
        tabs = [dict(side=0, ratio=.5, panes=[pane(left), pane(right)])]
        (root / 'session.json').write_text(json.dumps(
            dict(version=1, light=light, active=0, tabs=tabs)))
        env = dict(os.environ, ANOVA_DATA_DIR=tmp)
        if language:
            env["ANOVA_LANG"] = language
        app = subprocess.Popen(['target/release/anova-app.exe'], env=env)
        original = w.POINT()
        u.GetCursorPos(c.byref(original))

        def windows(menus):
            result = []

            @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
            def inspect(hwnd, _):
                if owner(hwnd) == app.pid and u.IsWindowVisible(hwnd):
                    name = c.create_unicode_buffer(128)
                    u.GetClassNameW(hwnd, name, 128)
                    if (name.value == '#32768') == menus:
                        result.append(hwnd)
                return True

            u.EnumWindows(inspect, 0)
            return result

        def keys(*codes):
            assert owner(u.GetForegroundWindow()) == app.pid
            for code in codes:
                u.keybd_event(code, 0, 0, 0)
            for code in reversed(codes):
                u.keybd_event(code, 0, 2, 0)
            time.sleep(.24)

        def popup(label):
            m = wait(lambda: windows(True), label)[0]
            info = Menu(cb=c.sizeof(Menu))
            assert u.GetMenuBarInfo(m, -4, 0, c.byref(info))
            count = u.GetMenuItemCount(info.menu)
            assert count > 0
            print(label, count, flush=True)
            return info.menu, count

        def dismiss():
            for _ in range(4):
                if windows(True):
                    keys(27)
            wait(lambda: not windows(True) and u.GetForegroundWindow() == hwnd,
                 "focus after Escape", 4)
            time.sleep(.3)

        try:
            hwnd = wait(lambda: windows(False), 'main window')[0]
            u.ShowWindow(hwnd, 3)
            time.sleep(.7)
            if u.GetForegroundWindow() != hwnd:
                u.keybd_event(18, 0, 0, 0)
                u.keybd_event(18, 0, 2, 0)
                u.SetForegroundWindow(hwnd)
            wait(lambda: u.GetForegroundWindow() == hwnd, "foreground")
            dpi = u.GetDpiForWindow(hwnd)
            if "M7_DPI" in os.environ:
                assert dpi == int(os.environ["M7_DPI"]), dpi
            print('DPI', dpi, 'light' if light else 'dark', flush=True)
            time.sleep(2)
            keys(117)  # F6
            keys(40)
            if os.getenv("ANOVA_MENU_CYCLES") == "1":
                import psutil
                from handles import snapshot

                proc = psutil.Process(app.pid)
                process = w.HANDLE(int(app._handle))

                def resources(label):
                    counts = snapshot(app)
                    print(label, "handles", proc.num_handles(), "ALPC", counts["ALPC Port"],
                          "GDI", u.GetGuiResources(process, 0), "USER", u.GetGuiResources(process, 1),
                          "threads", proc.num_threads(), "private", proc.memory_info().private, flush=True)

                resources("initial")
                for n in range(1, 65):
                    keys(16, 121)
                    wait(lambda: windows(True), 'native menu')
                    dismiss()
                    if n % 8 == 0:
                        resources(f"cycle {n}")
                for elapsed in range(15, 211, 15):
                    time.sleep(15)
                    resources(f"idle {elapsed}s")
                assert (left / "item.txt").read_bytes() == b"fixture"
                u.PostMessageW(hwnd, 16, 0, 0)
                assert app.wait(timeout=10) == 0
                return
            keys(16, 121)  # Shift+F10
            menu, count = popup('left Shift+F10')
            seven = None
            for i in range(count):
                name = c.create_unicode_buffer(256)
                u.GetMenuStringW(menu, i, name, 256, 0x400)
                if '7-zip' in name.value.replace('&', '').lower():
                    seven = i
                    break
            if seven is not None:
                rect = w.RECT()
                assert u.GetMenuItemRect(None, menu, seven, c.byref(rect))
                u.SetCursorPos((rect.left+rect.right)//2, (rect.top+rect.bottom)//2)
                wait(lambda: len(windows(True)) > 1, '7-Zip submenu')
                keys(40)
                keys(37)
                wait(lambda: len(windows(True)) == 1, 'Left arrow')
                print('7-Zip submenu, Down and Left PASS', flush=True)
            else:
                print('7-Zip submenu BLOCKED', flush=True)
            dismiss()
            keys(93)  # VK_APPS
            popup('left Context Menu key')
            dismiss()
            rect = w.RECT()
            u.GetClientRect(hwnd, c.byref(rect))
            point = (rect.right * 3 // 4) | ((rect.bottom * 3 // 4) << 16)
            for msg, flags in [(0x204, 2), (0x205, 0)]:
                u.SendMessageW(hwnd, msg, flags, point)
            popup('right mouse background')
            dismiss()

            # GPUI reads keyboard state, not just MK_SHIFT in the mouse message.
            # In split details view the first row is below the compact header.
            first_row = (rect.right * 3 // 4) | (round(265 * dpi / 96) << 16)
            second_row = (rect.right * 3 // 4) | (round(301 * dpi / 96) << 16)
            for target, location in [('background', point), ('folder', first_row),
                                     ('file', second_row)]:
                assert u.GetForegroundWindow() == hwnd
                u.keybd_event(16, 0, 0, 0)
                try:
                    wait(lambda: u.GetAsyncKeyState(16) & 0x8000, 'Shift down')
                    time.sleep(.08)
                    for msg, flags in [(0x204, 6), (0x205, 4)]:
                        u.SendMessageW(hwnd, msg, flags, location)
                    popup('right Shift+right-click ' + target)
                finally:
                    u.keybd_event(16, 0, 2, 0)
                dismiss()
                if language:
                    check_localized_selection(hwnd, language, right, target)
            keys(17, 65)
            keys(16, 121)
            popup('right mixed')
            dismiss()
            keys(17, 16, 70)
            for char in 'item.txt':
                u.SendMessageW(hwnd, 0x102, ord(char), 1)
            keys(13)
            time.sleep(.8)
            keys(117)
            keys(40)
            keys(16, 121)
            popup('search')
            dismiss()
            for d in [left, right]:
                assert (d / 'item.txt').read_bytes() == b'fixture'
            assert (right / 'Copy').is_dir()
            u.PostMessageW(hwnd, 16, 0, 0)
            assert app.wait(timeout=10) == 0
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=10)
            u.SetCursorPos(original.x, original.y)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--languages", action="store_true",
                        help="Check English and Chinese menu targets via UI Automation (PowerShell 7)")
    args = parser.parse_args()
    cycles = os.getenv("ANOVA_MENU_CYCLES") == "1"
    if cycles and args.languages:
        parser.error("Remove ANOVA_MENU_CYCLES to test both languages")
    for lang in (("en", "zh-CN") if args.languages else (None,)):
        for theme in ((False,) if cycles else (False, True)):
            check(theme, lang)
    print('PASS Escape, focus, original file contents and clean exit')
