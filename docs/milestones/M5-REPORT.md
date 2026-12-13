# M5 acceptance on Windows

**PASS for the M5 checks below.** Local Windows 11 x64 MSVC on an Intel Core i5-12600KF.
Code b6c9756 unless indicated. See [design](M5.md), [raw evidence](../validation/m5/)
and [hosted runs](https://github.com/ananwanan/AnovaFiles/actions/workflows/windows.yml?query=branch%3Afeat%2Fm5).
Use only new disposable directories. No other platform was tested.

[Windows CI on 9163685](https://github.com/ananwanan/AnovaFiles/actions/runs/49133440861)
passed all six commands on the final implementation. Subsequent changes
only update evidence. See the branch workflow for the latest documentation run.

## Local gates

* PASS formatting, locked workspace check, all-target Clippy with warnings
  denied and both locked builds. See [exit codes](../validation/m5/checks.txt).
  Cargo reports the existing proc-macro-error2 future incompatibility.
* PASS full local cargo test --workspace --locked after an authorized
  Explorer restart. Both native tests passed, with 39 passed overall,
  12 ignored and no failures. See [retest](../validation/m5/retest.txt).
  The following earlier runs were BLOCKED. On 87d3bee the
  default suite passed 38 with 11 ignored. On b6c9756 native_icons and
  shell_binds_single_and_multiple_file_selections waited over 60 seconds
  and the test process was stopped. A serial library run also stalled
  in native_icons. Windows Wait Chain Traversal showed a dependency on
  explorer.exe. The initiating cause is unknown. Retry the full command
  in a fresh interactive Windows session. The counts following the exit
  codes are a separate diagnostic run excluding those two tests (37
  passed, 12 ignored). Only the subsequent unfiltered run counts for acceptance.
* PASS 14 default operation integration tests. Run cargo test -p anova-fs
  --locked --test operations. Includes full queue shutdown, conflict
  cancellation, removal, stale source rejection, partial effects, fresh
  collisions, directory loss, permissions, locks, junctions and tab scope.
  The first shutdown implementation dropped nine results. Retaining
  the worker sender through drain fixed external_change_and_close.
  The workspace also exercised long Unicode browsing and journal recovery
  with corrupt, unsupported, pending and interrupted fixture data.
* PASS six opt-in tests. Set ANOVA_SECOND_VOLUME to an existing writable
  directory on D: with TEMP on C: and run cargo test -p anova-fs --release
  --locked --test operations -- --ignored --nocapture --test-threads=1.
  [Results](../validation/m5/m5-extra.txt) include a 2 GiB zero-filled
  local copy in 1.764 s (1161 MiB/s, caches uncontrolled, size checked),
  36.13 ms cancellation latency after a pause, cross-volume move,
  symbolic links, recycle and one million synthetic selected names shared
  by eight queued jobs with 10,000 rejected submissions during navigation.
* PASS [one million physical files](../validation/m5/million.txt). The old
  paired fixture contained only its child folder and failed the count check.
  Set ANOVA_STRESS_ENTRIES=1000000 and run cargo test -p anova-fs --release
  --locked --test local real_directory_stress -- --ignored --nocapture.
  New temporary files took 373.76 s to create. First batch 0.58 ms,
  last batch 614 ms, sorted completion 914.81 ms immediately after creation.
  This measures browsing. The million-selection queue test is separate.
  NOT RUN a million committed copies or physical power-loss injection.

## Release desktop trials

Use a new process-local LOCALAPPDATA and anova-app.exe from target/release.
Use Ctrl+L to visit Source, Ctrl+Shift+S to split and visit Target,
Ctrl+F6 to return and Down to select the first file.

* PASS at [100%](../validation/m5/100.png), [125%](../validation/m5/125.png),
  [150%](../validation/m5/150.png) and [200%](../validation/m5/200.png)
  on 87d3bee and 9163685. Copy alpha.txt across with Ctrl+Shift+C, select beta.txt
  and move with Ctrl+Shift+M. Check both endpoints, open Ctrl+J, check
  two history entries and clear with Alt+Shift+C. The first 200% run
  lacked the expected pane and the first 125% run missed the move.
  Repeats without the extra tab and with longer waits passed.
  On 9163685, the first 200% history clear left both entries present.
  Sending individual key events with 70 ms spacing passed on repeat.
  Restored 125%. Captures show the final implementation.
* PASS [4 GiB task](../validation/m5/m5active.txt). Pause via Alt+P,
  open and close another tab, resume, pause and cancel via Alt+X.
  Process write counters advanced less than 1 MiB during the pause and
  over 8 MiB after resume. An earlier staging length check was inconclusive
  because the open file reported zero. See [paused](../validation/m5/paused.png)
  and [cancelled](../validation/m5/cancelled.png). No stage remained.
* PASS [clipboard](../validation/m5/m5owner.txt). Cut two files, paste
  over one collision, replace the clipboard externally and use Alt+S.
  Both colliding files and external clipboard survived. The other moved.
* PASS [SMB loss](../validation/m5/m5net-result.txt). Map an unused drive
  to the disposable target via localhost SMB. Disconnect only this mapping
  during the [conflict](../validation/m5/net-before.png) and choose Alt+R.
  [Failure](../validation/m5/net-after.png) preserved both originals.
* PASS [short retention sample](../validation/m5/m5retention3.txt).
  Repeat the same cross-pane copy 50 times and skip each conflict.
  Check the active kind before each response. Retained 32 summaries.
  Private bytes rose 192512, threads fell from 54 to 52 and handles
  from 953 to 951. Earlier SendKeys attempts triggered Clipboard instead
  of Copy across. Only the explicit modifier sequence is counted.
  This sample cannot exclude long-term leaks.

## Remaining limits

Preparation and callbacks are cooperative. A blocked provider can delay
the serial worker. History is per profile, last writer wins. Only running
work with a saved marker is recoverable as interrupted. No automatic replay.
Detailed outcomes cover transfer and deletion roots. Single commands use
the task result. Failed regular copies without committed effects are the
only retry candidates. Paths are kept only in memory for task details.
