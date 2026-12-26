# M4 validation on Windows

**PASS under revised scope.** The maintainer approved option B after the post-merge review. The deferred independent owner-draw check subsequently passed in [M9.7](M9.7-REPORT.md#real-third-party-verification). The original status below applies to the M4 trials.
[Stage plan](M4.md) · [design](../ARCHITECTURE.md#m4-platform-ownership) ·
[raw files and captures](../validation/m4/).

Windows 11 x64 MSVC, VS 2026, pinned Rust 1.100.0, GPUI 0.2.2 and
gpui-component 0.5.1. Local D: fixtures, Release GUI, disposable
process-local LOCALAPPDATA and native keyboard and pointer injection.
No other OS was tested. Main 519f794 was verified before coding.

## Post-merge gate review

**Previously BLOCKED** pending a real third-party owner-drawn menu trial or an
explicit maintainer decision to defer that requirement. The frame
target is exploratory. All other mandatory rows below have PASS evidence.

* **PASS** Hosted Windows checks for [PR #7](https://github.com/ananwanan/AnovaFiles/actions/runs/49119955513)
  and [merged main](https://github.com/ananwanan/AnovaFiles/actions/runs/49122059377)
  at `dc22eef0e4b50f0c57d74f62f49251ffb8b3b587d631fa79faff4b7aec2bff23`.
  The merge tree matches the tested branch tip `2616e73`.
* **PASS** On that merge, reran
  `cargo test -p anova-fs --release --locked --lib native_owner_draw -- --ignored`.
  One passed, zero failed, ten filtered out (0.76 s). This exercises
  controlled callbacks only.
* **BLOCKED** Registration of handlers such as 7-Zip does not establish
  how they paint. The [sampled menus](../validation/m4/closure/menu-types.txt)
  and [WinRAR trial](#winrar-723-x64-follow-up) supplied no qualifying item.
  No new third-party GUI trial was run during this review. To retest,
  follow [Shell trials](#shell-trials) with a known compatible x64 handler
  and record its version, item flags, sizing, painting and dismissal.

## Acceptance register

| Stage and check | Result | Evidence or reproduction |
|---|---|---|
| 0 Base CI, pinned dependencies and HWND ownership | PASS | [Main Windows run](https://github.com/ananwanan/AnovaFiles/actions/runs/48981773751), backend inspection, runtime clipboard, menu and OLE trials |
| 0 M3 baseline, enumeration, retention and selection investigation | PASS | Measurements below and M3-REPORT. Overlapping runs are not a controlled comparison. |
| 1 Visible nonrecursive watches, coalescing, create, write burst, rename, remove and cancellation | PASS | native_changes_follow_the_visible_generation, two-lane tests and [live refresh](../validation/m4/m4-gui-live.png) |
| 1 Generation checks, selection reconciliation, operation refresh, split and session | PASS | Worker and projection tests, four-scale transfers and external changes in the Shell trial |
| 1 Path loss, saturation, SMB disconnect, scroll and focus | PASS | [Recovery](#recovery-trials). No record buffer to overflow. |
| 2 Shell directory, association, executable, drive icons and DPI | PASS | native_icons, four-scale captures and [loaded window](../validation/m4/m4-gui-smoke.png) |
| 2 Visible scheduling, bounded LRU, deduplication, placeholders, handle release | PASS | Resource trials, code inspection and corrupt PNG icon fallback. Process handles are not a per-provider leak proof. |
| 2 Shortcut and association refresh | PASS | [Shell trials](#shell-trials) |
| 3 Explorer copy and cut both directions | PASS | [Shell results](../validation/m4/result-shell4.txt). Used Explorer's folder and item COM verbs and AnovaFiles keyboard shortcuts. Checked contents and source presence. First Explorer keyboard automation did not paste reliably. |
| 3 Unicode, malformed payloads, lock, stale replacement, cancellation and partial task results | PASS | drop_list_round_trip including an unpaired surrogate and every truncated prefix, [contention](../validation/m4/result-board.txt), clipboard_partial_and_collisions |
| 3 Million paths and clipboard replacement during partial cut | PASS | [Clipboard trials](#clipboard-trials) |
| 4 Classic single/multi menu binding, message routing and keyboard invocation | PASS | shell_binds_single_and_multiple_file_selections populated both menus and queried CF_HDROP. [Shift+F10](../validation/m4/m4-gui-classic.png) is cropped to the app bounds. |
| 4 Pointer menus, submenu, stale selection fallback and owner-draw dispatch | PASS | [Shell trials](#shell-trials) |
| 4 Third-party owner-drawn item (deferred) | BLOCKED | No sampled extension exposed MFT_OWNERDRAW. |
| 5 Explorer bidirectional drag, copy, move and source retention | PASS | [Default](../validation/m4/result-drag.txt) moved out and copied in. [Ctrl out and Shift in](../validation/m4/result-dragmod.txt) copied out and moved in. Each direction checked both endpoints. |
| 5 Pane copy, Shift move, tab copy, conflict and Escape | PASS | [Internal](../validation/m4/result-internal.txt), [cancellation](../validation/m4/result-cancel.txt), [conflict](../validation/m4/m4-gui-dropconflict.png) |
| 5 External Escape, virtual descriptor rejection and alternate source | PASS | [Drag trials](#drag-trials) |
| 6 Virtual grid, thumbnail, corrupt image, icon fallback, per-pane persistence and session recovery | PASS | [Grid](../validation/m4/m4-gui-grid.png), session JSON check and native_roundtrip_and_interrupted_stage. Old v1 files default to Details. |
| 6 Oversized BMP, delayed provider and repeated replacements | PASS | [Image trials](#image-trials) |
| 7 Recycle safety, COM scope, cancellation and shutdown | PASS | All 16 operation tests including opt-in recycle, cross-volume, locks, ACLs, links, conflict and cancellation. Recycle checks non-following metadata after IFileOperation. No permanent fallback. |
| 7 Directory and tab stress, immutable selection scope | PASS | Resource data below, snapshot_excludes_later_arrivals. No metadata or durability guarantees beyond M2. |
| 7 Local commands | PASS | [Exit codes](../validation/m4/m4gates.txt). 33 default tests passed, nine ignored. Release relink initially hit Windows error 5 while the GUI held the executable. Closed the test instance and reran successfully. Existing proc-macro-error2 warning remains. |
| 7 Hosted PR and merged main | PASS | [PR](https://github.com/ananwanan/AnovaFiles/actions/runs/48997259630) and [main](https://github.com/ananwanan/AnovaFiles/actions/runs/48998633444) |
| 7 Stretch frame target | FAIL | p95 exceeded 16.67 ms at three sizes. This is not a functional release threshold. |

The first outbound drag trial on a worker failed to release capture and
required stopping the isolated process. The corrected implementation only
parses paths there and starts the native loop on the window STA. Retests
exited normally. GPUI's copy-only target was replaced for Shift moves.
The grid and clipboard trials also ran after this change. Windows Shell
extensions can execute arbitrary in-process code. A provider can stall the
worker, and OLE data retrieval can stall a native drag. No hang isolation.

## Repeatable measurements

Run the README validation commands and the M3 report opt-in operation
commands. From the repository root run the following on a disposable SSD.
The generator leaves the directory for GUI trials and requires a fresh root.

~~~powershell
pwsh -File docs/validation/m4/fixtures.ps1 -FixtureRoot D:\AnovaM4Fixtures
$env:ANOVA_RESOURCE_TRACE = '1'
cargo run -p anova-app --release --locked
~~~

Each folder contains N empty files plus Child. The original generator used
Rust with the same filenames. Use the [M2 input method](M2-REPORT.md#performance)
at 125% and a separate session per size. Five Alt+Up transitions from Child,
20 Down highlights from clear selection, four seconds of wheel input.
Windows.Graphics.Capture frame ticks are 100 ns. The first 100k trial failed
to return to the empty pixel in 300 ms. Retried 100k and 1M with 1,600 ms
between returns. That delay is outside the timed interval. GUI trials and
DPI checks preceded the final drop-target and failed-navigation refinements.
They are local development observations, not a final-head benchmark.

Values in ms are median / inclusive p95. WS and private bytes are end
samples rounded down to MiB. Raw gui-N.json includes peak WS, frames-N.txt
contains all timestamps, and cache-N.txt records final image occupancy.

| N | First visible | Key to highlight | Frame | Frames | WS / private | Threads / handles |
|---:|---:|---:|---:|---:|---:|---:|
| 1k | 28.48/35.80 | 16.51/22.43 | 22.22/22.22 | 206 | 125/141 | 56/1000 |
| 10k | 27.14/42.64 | 23.14/34.60 | 16.67/22.22 | 215 | 126/142 | 56/973 |
| 100k | 39.09/44.54 | 20.57/32.89 | 16.67/22.22 | 219 | 152/170 | 53/962 |
| 1M | 25.82/40.27 | 16.08/27.40 | 16.67/16.67 | 237 | 421/443 | 54/967 |

[Early log](../validation/m4/base.log) contains M3 through 100k and a
pre-optimization M4 million run. The [preserved M3 executable trial](../validation/m4/m3-million.txt)
includes the timing line transcribed from stderr. Its million run overlapped
early M4. Last batch / sorted completion was 245.66 / 248.41 s for M3 and
237.67 / 238.01 s for early M4. The worker previously reopened metadata
per entry. Windows enumeration already returned it.

[After switching to DirEntry metadata](../validation/m4/final.log), worker
first / last / projected times were 0.483 / 0.804 / 1.11 ms, 1.16 / 15.43 /
20.02 ms, 0.556 / 81.01 / 115.50 ms, and 0.623 / 748.70 / 1180 ms. A second
million run measured 0.798 / 746.37 / 1140 ms. The final gap includes sort,
index construction and delivery. Timings exclude GUI rendering. Caches and
concurrent load differ. Ctrl+A on the complete million projection took
9.43, 22.20 and 25.05 ms versus M3's historical 231–239 ms. Editing or
reconciling that selection may still materialize a full map.

Repeat the M3 tab procedure (ten groups of 99 plus ten). [Samples](../validation/m4/m4-pooled.jsonl)
show private bytes from 146,522,112 to 148,750,336 after 1,000 cycles.
[100 tabs](../validation/m4/m4-gui-hundred.png) were open simultaneously.
The 16-second dual sample was still loading. A separate run waited until
[both sources were ready](../validation/m4/m4-dualready.txt). Each held
1,000,001 entries, with 66 cached images and 105,600 bitmap bytes in total.
[Process data](../validation/m4/m4-dualrun.jsonl) show WS 779,272,192,
private 813,309,952, 56 threads and 979 handles. Four seconds after closing
the [loaded pair](../validation/m4/m4-gui-loaded.png), WS was 131,313,664.

**PASS** at [100%](../validation/m4/100.png), [125%](../validation/m4/125.png),
[150%](../validation/m4/150.png) and [200%](../validation/m4/200.png) for
the M3 split copy/move, divider, theme, filter, restart and conflict sequence.
Restored 125% and verified the Cargo launch at scale 1.25.

## Native Delete regression

**PASS** on Windows Release at 125%. Right-click a disposable file and
choose Delete in the classic Shell menu. The [recycle confirmation](../validation/m4/delete-confirm.png)
appeared directly. Escape preserved both files. After repeating with a
multiple selection and cancelling, confirming a single selection moved
only the chosen file to the Recycle Bin. The Shell namespace confirmed its
original folder. The binding test checks the canonical Delete verb for
both one and two files. Workspace tests, formatting, Clippy, check and
both builds passed locally.

## December 13 follow-up

**Open.** Third-party owner drawing remains unverified. M5 has not started.
Verified origin/main 026e8d817e071972f007116706783f3d3b115a7797fcaf8cf56ac5bffad4bdf2.
The changes add tests and evidence only. [CI at 667aa90](https://github.com/ananwanan/AnovaFiles/actions/runs/49000051395)
predates the owner-draw test. Check the [branch workflow](https://github.com/ananwanan/AnovaFiles/actions/workflows/windows.yml?query=branch%3Atest%2Fm4-closure)
for later commits. [Local checks](../validation/m4/closure/closure-final.txt)
at 24372b9 passed all six commands. Workspace tests passed 35, failed 0,
ignored 11. Two ignored tests ran separately. The proc-macro-error2 warning remains.

[Raw evidence](../validation/m4/closure/) uses the m4-gui- prefix for
screenshots. December 12 Release trials (churn, pointer menus, partial cut,
Explorer Escape, large board and BMP) were recovered from local artifacts
before the Shell Delete change. No binary hash was recorded. December 13
GUI tests used a fresh Release build of merged production code at 125%.
Use disposable folders, an isolated Windows session, private LOCALAPPDATA
and ANOVA_RESOURCE_TRACE=1.

~~~powershell
cargo test -p anova-fs --locked watcher_recovers_after_directory_loss
cargo test -p anova-fs --locked full_channel_retries_invalidation
cargo test -p anova-fs --release --locked --lib million_path_clipboard -- --ignored --nocapture
cargo test -p anova-fs --release --locked --lib native_owner_draw -- --ignored
~~~

### Recovery trials

* Rename the watched folder away. The worker signaled Changed, failed
  refresh, reopened the recreated directory with one file and detected
  the next write. Passed locally and with TEMP and TMP on loopback UNC.
  The saturation test fills the only output slot before a real change,
  then verifies delivery after draining. FindFirstChangeNotificationW
  invalidates the whole listing.
* Map a fresh fixture subfolder on localhost D$ to a free drive without
  persistence. Open it with a.txt and write b.txt locally. Disconnect
  only this mapping with the watch active. The listing showed a notice
  within eight seconds. Add c.txt offline, reconnect, press F5 and
  add d.txt locally. Captures smb1 through smb4 show 2, 2 with notice,
  3 and 4 entries. The last update was automatic. This covers mapping
  loss, not physical packet loss.
* Create a.txt and item001.txt through item100.txt. Select item024 with
  25 Down presses. Over four seconds create, rename and remove 3,186
  transient files, then add zzz.txt. Trace reached 102 items. The RGB
  crop (260,350) to (550,940) of stable1 and stable2 is identical.
  Ctrl+C still yielded item024, Down then Ctrl+C yielded item025.
  Alt+Up and Alt+Left restored the path. See result-churn.txt.

### Clipboard trials

* The child process checks for a noninteractive window station. One
  million synthetic absolute paths (32,000,022 bytes) round-tripped
  with Cut and full set equality. Release samples took 3.13 and 8.68
  seconds from publish through comparison, excluding construction.
  The 70,000,022-byte case failed before replacement with unchanged
  sequence. A named station attempt failed with access denied. The
  final test uses an unnamed station.
* result-largeboard.txt records 10,001 GUI paths and a preserved text
  sentinel after oversize Ctrl+A, Ctrl+C. For result-owner.txt, cut
  a.txt and b.txt into a folder already containing a.txt. Replace the
  clipboard with text during conflict and select Skip. The replacement
  survived, both a.txt files remained and b.txt moved. See changedowner.

### Shell trials

* Right-click four selected items at window-relative (298,290) times
  scale. Compare pointer-100, -125, -150 and -200 with m4more.log.
  The menu follows the horizontal anchor. At 200% the Shell shifts it
  up to fit. Captures are window crops. At 125% hover 7-Zip to expand
  seven entries (submenu). Move a selected file away immediately
  before Shift+F10 to reproduce closureFallback.
* The controlled IContextMenu3 test uses an MF_OWNERDRAW popup and
  the production subclass. It requires actual WM_INITMENUPOPUP,
  WM_MEASUREITEM and a successful GDI fill during WM_DRAWITEM.
  GetMenuItemInfoW with MIIM_FTYPE found no MFT_OWNERDRAW in the
  30-entry text menu, five sampled submenus or the seven additional
  selections in menu-types.txt. To close this check use an isolated
  image with a known owner-drawn third-party handler, confirm the flag,
  inspect sizing and painting, expand its submenu and dismiss with Escape.
* Create a GUID extension under HKCU Software/Classes and set only
  DefaultIcon to shell32.dll,3 then shell32.dll,31. Notify
  SHCNE_ASSOCCHANGED, wait two seconds and press F5 each time. Compare
  assoc3 and assoc31 with the Shell references ref3 and ref31. The
  file changed from folder to recycle icon while the .lnk with explicit
  index 3 retained the folder icon. Temporary keys were removed.

### Image trials

* Overwrite b.png in Grid with solid 160-square PNGs every two seconds.
  Pixel (875,368) in closureRed, Blue, Lime and Magenta matched each
  color. Hold c.png exclusively with one invalid byte. Down selected
  the first tile and a generic icon appeared with pending=0
  (closureLocked). Release and copy the magenta file over it. Pixel
  (1285,368) became magenta (closureRestored). The 8192-square one-bit
  BMP drained to zero pending with 106,400 bitmap bytes and responsive
  input (result-largeimage.txt).
* Serve 125.png as a.png from a disposable read-only WSL2 FUSE mount.
  Sleep 12 seconds on offset-zero reads. Open the UNC mount in Grid.
  F6, Down and Escape changed selection while pending=1 (net1, net2).
  After release, pending=0 and the thumbnail appeared (net3). Stop
  the fixture server, wait eight seconds and press F5 (net4, net5).
  Remount with b.txt added and refresh (net6, two entries). Live
  notifications were unsupported there even before disconnection.
  This stalled provider I/O. Permanent decoder deadlock was not tested.

### Drag trials

* Drag a.txt to an empty Explorer fixture folder. Press Escape over
  the target before releasing. result-extcancel.txt records the
  source present and destination absent.
* Use a separate STA WinForms DataObject and DoDragDrop with Copy.
  Offer FileGroupDescriptorW for virtual.txt plus FileContents without
  FileDrop. The modal call returned None in 1,936 ms with zero files.
  Repeat with FileDrop for a real a.txt. It returned Copy in 1,918 ms
  with one correct file and intact source. Intervals include deliberate
  pointer motion. Earlier attempts exited prematurely or lacked a working
  positive control. Only the paired run with the source activated and
  pointer movement on an independent thread is counted.

### WinRAR 7.23 x64 follow-up

**PASS for the classic bitmap submenu. Third-party owner drawing remains BLOCKED.**
The installed configuration had NewContextMenu=1 and LegacyMenu=0.
Right-clicking fresh RAR and ZIP files did not expose a WinRAR entry in
the app's classic menu with those defaults. The modern menu is out of scope.

For an isolated classic-menu trial, create a random extension and matching
ProgID under HKCU Software/Classes. Set the extension default to that ProgID.
Under the ProgID set shellex/ContextMenuHandlers/WinRAR to the installed
CLSID {B41DB860-64E4-11D2-9906-E49FADC173CA}. Notify SHCNE_ASSOCCHANGED.
In the Release app right-click a sample with this extension, hover WinRAR,
inspect its submenu and dismiss with Escape. Remove the temporary keys.
The trial left WinRAR preferences unchanged.

The [capture](../validation/m4/closure/m4-gui-winrar-sub-fixture.png)
shows the four commands and their icons. GetMenuItemInfoW with MIIM_FTYPE
returned zero for the parent and each command. A separate x64 STA probe
initialized the installed IShellExtInit with Shell data objects and queried
IContextMenu with CMF_NORMAL. Text, RAR, ZIP, directory and paired archive
selections produced 4, 5, 5, 4 and 9 submenu entries including separators.
Commands used bitmaps, separators reported 0x800 and no item had the
MFT_OWNERDRAW bit (0x100). No archive command was invoked.

## Follow-up, 2026-12-22

The new adapter passed deterministic native drawing and real classic menu interaction. An independent MFT_OWNERDRAW provider remains BLOCKED. Aggregate ALPC port counts fell during the longer idle trial. See [M9.7 evidence](M9.7-REPORT.md).

## Follow-up, 2026-12-26

**PASS** for ContextMenuMaster v0.7 x64 on the production adapter.
The [independent trial](M9.7-REPORT.md#real-third-party-verification) verified
measurement, drawing, submenu interaction, cancellation and teardown at
four DPIs in both themes. The original WinRAR bitmap result is unchanged.
The separate Bandizip USER growth and aggregate thread observations
remain provider-specific limitations.
