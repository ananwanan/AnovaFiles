# Classic Shell menus on Windows

Right-click a file, a selection, or the unoccupied part of a physical file
pane. Shift+F10 and the Context Menu key open the same native menu when the
list has focus. Arrow keys, Enter and Escape belong to Windows during menu
tracking. Shift+right-click follows the same route as right-click for both
items and the folder background. Use the toolbar for AnovaFiles commands.
Shell handlers are arbitrary **in-process** code. A handler can hang, crash
the app, access the selection or run its own operations without an
AnovaFiles confirmation. A dedicated thread does not isolate native faults.

## Ownership and dispatch

The GPUI listener captures a pane ID, navigation generation, original
selection and physical screen anchor. Pane capture activates the correct side
before the row's right-click listener. Consuming the row event prevents a
second menu from opening on the background. App commands remain available if
construction fails, a selection exceeds 2,048 entries, or a virtual search
background has no unambiguous Shell folder. Archives use their own commands.

A lazily started STA per window initializes OLE and resolves native paths
to owned PIDLs. Its queue accepts one waiting job. While idle, it dispatches
up to 64 pending Windows messages before a wait of up to 50 ms. Reuse fixed
GDI growth seen with a fresh apartment for each menu. An initial increase in
ALPC handles during aggregate queries receded after an extended idle
interval. See the report for measured counts and remaining limits.
The copied Shell item array supplies the selection handler. Folder backgrounds
use the folder's view object instead of the parent's item menu. The worker
retains no PIDLs after array construction. Each allocation has one task
allocator release. The per-menu COM interfaces stay on that thread and are
released before OLE shutdown.

* [QueryContextMenu](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-icontextmenu-querycontextmenu)
  has IDs 1 through 32767 available. The worker validates the returned range
  and the selected command before subtracting the base. Sparse IDs are valid.
* A borrowed HMENU tree is checked at each synchronous notification. A
  dynamic submenu can acquire new children while open. INITMENUPOPUP,
  UNINITMENUPOPUP and MENUCHAR require an owned handle. DRAWITEM must name
  an owned menu containing an item with the same command ID, opaque data and
  either MFT_OWNERDRAW or a callback bitmap. MEASUREITEM omits the HMENU,
  so the same item check searches the current tree. A stale draw after
  replacement or a matching ID in another submenu cannot pass this check.
* Use [HandleMenuMsg2](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-icontextmenu3-handlemenumsg2)
  when available and return its LRESULT only on S_OK. A version 2 provider
  receives supported notifications once and cannot supply MENUCHAR results.
  Unhandled notifications continue down the subclass chain. GPUI never draws
  third-party items.
* A scoped subclass uses a thread-local weak reference, upgraded per call.
  The callback releases the thread-local borrow before COM entry. Reentrant
  window destruction marks the route dead and removes the subclass. Normal
  teardown removes it and destroys the host. The popup guard owns only the
  root and destroys its submenu tree. Shell-supplied HBITMAP, HICON, item data
  and device contexts remain borrowed. Focus returns to the original window
  only if the host still has foreground ownership.
* After tracking, compare the original objects' volume and file numbers again.
  Checked search selections also validate metadata. The canonical Delete
  verb goes to the app's Recycle Bin prompt for the captured selection. Other
  commands use numeric offsets in both verb fields with Unicode invocation
  and the screen point. The UI refreshes only the original live generation.
  Shell code and path-based invocations can still race external changes.

## Verifying an extension

Use the [M9.7 test procedure](milestones/M9.7-REPORT.md) on a disposable
Windows desktop. The inspection tool queries
[MENUITEMINFOW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-menuiteminfow)
by position with MIIM_FTYPE. Only MFT_OWNERDRAW qualifies, irrespective of
an icon, bitmap or callback flag. The deterministic test provider is compiled
only for tests. It is never registered. Do not install an extension or
change handler registration on a user machine for this check.

The [independent extension probe](validation/m9.7/provider.ps1) builds the
unmodified x64 Shell handler from pinned ContextMenuMaster v0.7 sources.
It activates the DLL through a manifest beside a private test executable.
The production STA, popup and subclass code run there with a real GPUI
owner window. The DLL is absent from the application and its distribution.
This measures direct handler compatibility. The Shell's aggregate menu
can include other providers with different behavior and resource costs.

## Release regression

On an unlocked Windows desktop, use x64 Developer PowerShell and run
`./docs/validation/m9.7/provider.ps1 -Percent 125 -Cycles 16` at 120 DPI.
The probe checks source hashes, menu flags, real drawing callbacks,
submenu navigation, dismissal, focus, sentinels, unload and resource counts.
Run the installed-handler trial separately with
`cargo test -p anova-fs --locked --release --lib shell_menu_cycles -- --ignored --nocapture`.
The fresh-STA comparison is a historical negative control. It is not the
production path. See the [M10 report](milestones/M10-REPORT.md) for results.
