# Using AnovaFiles with a keyboard on Windows

## Focus and selection

Press **F6** to return to files, **Ctrl+L** for the address and **Ctrl+F** for
a filename filter. **Tab** and **Shift+Tab** move between the file list, address,
visible filter, advanced search fields and open preview. The active file
list has a focus outline. The selection fill is independent of focus.

Use **Home**, **End**, **Page Up**, **Page Down** or arrows to move. Hold
**Shift** to extend. In the grid, Left and Right move by one item.
**Ctrl+A** selects the current projection. During initial loading the rows
available for selection are a preview. Wait for loading to finish to select
the entire folder. **Enter** opens the selected entry. **Space** opens
Quick Look and **Escape** closes it. The file name cell truncates long
labels. Hover for the full label or read the focused name through UI Automation.

- **Ctrl+T**, **Ctrl+W** and **Ctrl+Shift+R** open, close and reopen tabs.
  **Ctrl+Tab** and **Ctrl+Shift+Tab** cycle through them.
- **Ctrl+Shift+S** toggles the split. Use **Ctrl+F6** to change the active pane.
- **Ctrl+Shift+F** opens filename search. Tab advances through its inputs.
- **Shift+F10** requests the classic native menu. Windows and the installed
  extensions control the menu content and mnemonic behavior.
- **F2** renames. In an operation prompt, Tab and Shift+Tab cycle within
  that prompt. Check the focused action before pressing Enter. Escape cancels.
- **Ctrl+J** shows tasks and recovery. Review [recovery](RECOVERY.md)
  before dismissing a notice. **Ctrl+Shift+T** switches between light and
  dark themes. Theme, preview and workspace preferences persist per profile.

## Windows accessibility provider

GPUI draws custom controls in one HWND. The [Windows UI Automation provider](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-providersoverview)
for that window publishes a small snapshot of the active surface. A file list
announces the pane and focused name. ItemStatus and HelpText carry counts,
loading state, editable field values and contextual instructions. Edit, List,
Document, Pane, Group and StatusBar roles distinguish navigation, results,
preview, prompts, tools and task summaries. A modal replaces the background
regions. The archive prompt does not publish a password.
Region names, selection states and instructions follow the
[interface language](../README.md#interface-language). Automation IDs,
file names, paths and editable values stay the same across languages.

Providers answer tree and focus queries using the snapshot. The bridge raises
a focus event for a changed focused region on the foreground window when
clients are listening. Navigating a million files does not allocate a million
automation objects. The read-only bridge exposes at most 17 files around the cursor, with a position, total,
selection state and focused row. It has no
text editing or invoke patterns, programmatic SetFocus or per-control screen
bounds. A screen reader may announce a region without reading all controls.
Use the documented keyboard commands for actions. Third-party dialogs and
native Shell menus have separate providers.

## Reproduction

Build the locked workspace in Release. Use an unlocked, single-monitor
Windows desktop, PowerShell 7, Python 3.11 or later, Pillow and psutil.
Run `./docs/validation/m10/matrix.ps1` from the checkout. The script uses
Windows Settings, restores the initial DPI in a finally block and verifies
the actual child DPI. It creates isolated profiles and long Unicode names.
A separate PowerShell process uses UI Automation to check focus, names,
states and modal traversal while the Python driver sends foreground-checked
keys. It verifies file contents and saves client-area PNGs for normal,
maximized, compact, prompt and recovery layouts in `target/m10-desktop`.
See [acceptance](milestones/M10-REPORT.md) for tested combinations and
the distinct Narrator trial.

For a single-scale check, run the following with the Release binary on
an unlocked desktop. Each command uses a temporary profile. The menu test
opens native popups on a background, folder and file in both languages and
themes. It checks the selected rows after Escape without invoking a verb.
The desktop trials check focus, modal actions, search, split panes and
recovery acknowledgement. Optional lifecycle rounds use English toolbar
coordinates.

```powershell
python -X utf8 -B -u docs/validation/m9.7/desktop.py --languages
python -X utf8 -B -u docs/validation/m10/desktop.py --language en --out target/m10-en
python -X utf8 -B -u docs/validation/m10/desktop.py --language zh-CN --out target/m10-zh
```

For the attended reader test run `python -B docs/validation/m10/reader.py`.
Use Windows Narrator with the test window. Click Bravo.txt, move Down, then
press Home. Listen for Charlie.txt at position three of three and Alpha.txt
at position one of three. Check the selected state independently with
UI Automation. Close the application with Alt+F4 and exit Narrator if it
was started for this trial. The script checks shutdown and unchanged files.
It cannot verify speech by itself.

## Desktop audit

The [record](validation/m10/desktop.txt) includes the two themes at four
scales, twelve separate lifecycle rounds in one process and a manual
speech check. Earlier trials lost foreground ownership during Settings
transitions and stopped before sending the next key. The driver now
initializes the external reader before activating the window for input.
The complete matrix passed after that change. Never share foreground input
with another launcher, menu experiment or person during a trial.

| Surface | Review and evidence |
|---|---|
| Window, sidebar, tabs and toolbars | Verify client layout at three sizes, theme and tab restoration. The active pane and toolbar change together. Commands can scroll horizontally at narrow widths. |
| Address, filter, details and split panes | Check F6, forward and reverse Tab, focus outline, Home, End, arrows, Shift selection, page movement, full Unicode name via tooltip and UI Automation, and pane switching. |
| Search and index manager | Verify field names and ordering, focus transitions, interrupted scan recovery and a subsequent full generation. Use the M9.6 desktop procedure for enrollment and error paths. |
| Native menu and operation prompts | Verify foreground return from a native menu, Save and Cancel traversal, Escape, dismissal and unchanged sentinel files. |
| Archives and compression | The full-screen dialog groups its inputs and focusable commands. Action buttons use the theme focus color. The accessible title differentiates create, extract, password, volume, filter and details. Check password cancellation and encrypted extraction separately. |
| Quick Look, batch rename and tools | Check return to files, keyboard movement and cancellation. Hash, duplicate and usage views share the tool controls. The native worker checks separately verify their results. |
| Task center, recovery and settings | Verify the compact recovery card, two-step acknowledgement, tab and theme persistence. Preferences are in the workspace, with no standalone Settings window. |

On this desktop Windows reported error 1409 when probing Ctrl+Alt+T
and Ctrl+Alt+E. Other applications can own these global shortcuts. Use
the Tools button, Extract all button or Ctrl+A then Ctrl+E in an archive.
No existing hotkey registrations need to be removed.
