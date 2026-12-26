# M9 Advanced Tools | Windows acceptance

## M9.1 through M9.9

See the [consolidated release-build checks and exit criteria](M9.9-REPORT.md)
for the current Windows development branch. The opt-in SQLite index,
classic Shell menu checks and additional archive formats extend the
original scope below. The [100,000-file comparison](../validation/m9.9/paired.txt)
covers disk usage and persistent indexing on identical input. The newer
scanner also tests a pinned directory against same-name replacement,
ordered parallel inspection, hard links, overlapping roots and per-file
errors. The limits on resident rows, Shell recycling and interrupted jobs
still apply.

## Original advanced tools delivery

2026-12-20, Windows x64 MSVC, branch **feat/m9-complete**. The default
branch remained at [9787ab5](https://github.com/ananwanan/AnovaFiles/pull/14),
the M9.1 merge. Work resumed on the existing branch at b4c6d00. The
release application was exercised at 8ebc7a8 and again after the journal
fix at a7e1f42 and the compact layout fix at 2acdde4. The sections below the divider are historical. Their counts,
timings and open items describe their respective revisions.

[Usage](../../README.md#advanced-tools-on-windows) ·
[Design](../ARCHITECTURE.md#m9-native-tools) ·
[Commands and prerequisites](../validation/m9/final/README.md) ·
[Local output](../validation/m9/final/local.txt) ·
[Windows workflow](https://github.com/ananwanan/AnovaFiles/actions/workflows/windows.yml?query=branch%3Afeat%2Fm9-complete)

## Acceptance gates

| Area | Status | Evidence and bounds |
| --- | --- | --- |
| Baseline and scope | PASS | [Main CI](https://github.com/ananwanan/AnovaFiles/actions/runs/50441930690) and [previous branch CI](https://github.com/ananwanan/AnovaFiles/actions/runs/50467515345) succeeded. M7.4 and M10 remain separate. |
| Shared scanning | PASS | Ordered iterative local traversal, pinned native parents, duplicate and overlapping inputs, identity checks, attribute and recursion policies, cycle avoidance, partial errors, bounded updates and cancellation. Native tests include long paths, links, Unicode, denial, replacement and disappearance. |
| M9.1 planning and execution | PASS | Rules, case, swaps, conflicts, staging, rollback, cancellation and session Undo. [Release plan and disk probes](../validation/m9/final/rename.txt) and four-item desktop rename with content verification. The Ctrl+Alt+R shortcut is unchanged. |
| M9.2 calculation | PASS | Six known answers, multi-chunk streams, expected digest and explicit statuses, locked and changed inputs. One read pass for selected algorithms. A cancelled 4 GiB + 1 byte fixture restarted and finished. |
| M9.2 verification and reports | PASS | GNU and BSD round trips, BOM, line endings, validation, duplicates, missing paths and escape attempts. Clipboard, CSV quoting, JSON, cancellation, no-clobber and stamp-bound overwrite. The desktop probe verified one good and three refused or missing references. |
| M9.3 detection and estimates | PASS | Size pruning, SHA256 buckets, forced collision partitioning, streaming equality, middle-byte differences and independent identity. Hard-link aliases have no independent savings. Tests cover group filters, ranking and preservation of a keeper. |
| M9.3 cleanup | PASS | Separate review and confirmation, full preflight and live pair check with locked keeper. Changed or missing keeper prevents cleanup. Real recycling left one of three copies. Failed staging restores exclusively, including the competing-name test. See Shell limits below. |
| M9.4 accounting | PASS | Logical, allocated and direct totals, partial descendants, overflow, extension and largest-item views, deterministic link ownership and multi-root navigation. NTFS and mapped-drive measurements below. |
| M9.4 visualization | PASS | Native binary treemap, normalized area and bounds, deterministic positions, hit tests, bounded tail, selection, directory tree and breadcrumbs. Actual resize, selection and drill results in the matrix. |
| M9.5 shell | PASS | Toolbar and context routing, active pane, ZIP restrictions, keyboard focus and copy, native preview, wheel scrolling and virtualized tables. [Desktop regression](../validation/m9/final/desktop.txt) and [display matrix](../validation/m9/final/matrix.txt). |
| Tasks and lifecycle | PASS | M5 IDs, task history, bounded channel, progress, shutdown, recovery, scan replacement and stale rejection. Long operations run off the GPUI thread. Interrupted jobs are reported without automatic replay. |
| Existing file manager | PASS | Startup, history, parent and address bar, tabs and reopening, selection, dual panes, file operations, watcher, search, Quick Look, thumbnails, ZIP browse/create/extract/cancel and both themes. See [native tests](../validation/m9/final/native.txt) and the desktop traces. |
| Stress and performance | PASS | Actual measurements below, including two 100,000-file passes and a full 49-tile layout. The sole batch planning target was met. |
| Local checks | PASS | All six repository commands exited zero. 122 passed, 0 failed, 29 ignored by default. 16 distinct ignored tests passed separately. Existing proc-macro-error2 2.0.1 future compatibility notice. |
| Hosted Windows for the delivered revision | NOT RUN at capture | The push creates this check. The final verdict requires a completed, successful Windows run for the exact delivered SHA. Use the query below or the run linked with the delivery. |

For the hosted gate use GitHub CLI with repository read access after
pushing the branch. Confirm that headSha equals the delivered revision,
status is completed and conclusion is success. If it fails, inspect
the failed step, correct it and repeat validation on the replacement SHA.

~~~powershell
gh run list --workflow Windows --commit (git rev-parse HEAD) --json headSha,status,conclusion,url
~~~

## Desktop evidence

The native GPUI application ran on a 2560 × 1440 primary display. Each
matrix cell covers all three new tools maximized and at 1120 × 680 and
840 × 570 logical outer sizes. The test confirms five checksum rows, two
duplicates, five storage children and a single child after a directory
drill. Each resize triggers an explicit F5 replay. The harness checks the
real window DPI, uses a temporary profile and restores 125% scaling.

| Window DPI | Scale | Dark | Light |
| ---: | ---: | --- | --- |
| 96 | 100% | PASS | PASS |
| 120 | 125% | PASS | PASS |
| 144 | 150% | PASS | PASS |
| 192 | 200% | PASS | PASS |

The matrix includes Tab, Shift+Tab, Enter, Escape, Ctrl+A, Ctrl+C, F5,
F6, Tasks, no selection, one selection, multiple selection, Unicode,
watcher refresh from four to five files, closed tabs, manifest errors,
cancellation, long paths and shutdown. The [captures](../validation/m9/final/)
are representative, unedited client images. Specific examples include a
[small storage view](../validation/m9/final/96-dark-4-storage-small.png),
[duplicate results](../validation/m9/final/120-light-4-duplicates-normal.png)
and [checksums](../validation/m9/final/192-dark-4-checksums.png).
The 48 sessions in matrix.txt use the 8ebc7a8 binary for keyboard,
manifest and shutdown tests (extended), and 2acdde4 for all final
layout, long-path stress, navigation and watcher tests (delivered).
All 24 post-fix trials passed, including the 120 DPI watcher and
the previously interrupted 96 DPI history probe. The 40 matrix
disk scans took 0.562–0.787 s including the harness polling interval.

A [30-scan replay](../validation/m9/final/long.txt) on 2acdde4 used
one 120 DPI dark session. Each scan took 0.541–0.710 s. After the first
scan, handle samples ranged from 1,000 to 1,005. Five seconds after the
last scan, the process had 1,003 handles, 54 threads (the initial count)
and a working set of 148,979,712 bytes. No sustained per-scan growth
was observed in this sample.

Additional 120 DPI dark trials exercised large-file restart, task
replacement, confirmed recycling, rename, copy, cut, paste, folder
creation, pane move, deletion and ZIP. All mutations used fixtures.

Early probes caught duplicate activation on Enter, an intermittent
toolbar click during initialization and missed history updates. One 120 DPI watcher probe also timed out
waiting for the second scan in the journal. Its cause was not isolated. GPUI now
handles focused button activation once. The matrix uses the keyboard
entry point and checks the original toolbar separately. A 96 DPI run
left the fifth completion absent from the on-disk history. A held reader
reproduced Windows error 5 even with delete sharing. The worker now
retries the same flushed journal for up to 63 ms of requested sleep.
A persistent conflict fails without replacing the last good history.
The drive probe also waits for the export completion before closing.
At 144 DPI a narrow path column clipped filename endings. The column
budget now accounts for the directory tree and preserves the suffix
of a Unicode filename.

## Release measurements

Host Intel Core i5-12600KF, NTFS, Rust 1.100.0, Windows SDK 10.0.28000.0.
[Initial sample](../validation/m9/final/first.txt) used the earlier
526a225 runtime with the bb1116b fixture. [Repeat](../validation/m9/final/repeat.txt)
used the later scanner alongside builds and desktop tests.
[Additional tests](../validation/m9/final/additional.txt) include the
large projection, live changes, symbolic links, full layout and journal.
The [final service replay](../validation/m9/final/acceptance.txt)
at a7e1f42 reran all five ignored tools tests, the batch benchmarks
and four native operation probes during the desktop trials. It recorded
15.58 ms for the 10,000-name plan, 11.87 s for disk rename and 14.88 s
for Undo. The 1 GiB SHA256 and six-algorithm times were 720 ms and
7.74 s. The 49-tile layout took 2.751 microseconds. Real storage passes
took 12.95 and 13.39 s with the first partial batch in 26.84 and
26.23 ms. Peak working set was 126,664,704 bytes with 127 sampled
handles. Cancellation to exit took 3.52 ms for hashing, 0.46 ms for
duplicate traversal and 0.72 ms for storage traversal.
Results include normal Windows caching. Test-generated zero ranges can
be cached or synthesized. Timings do not measure raw device bandwidth.

| Workload | Observation |
| --- | --- |
| M9.1 plan, 100 / 1,000 / 10,000 / 100,000 names | 0.082 / 0.753 / **7.573** / 82.895 ms. Target below 100 ms for 10,000. |
| M9.1 disk, 10,000 items | Preview 497 ms, rename 4.743 s and Undo 4.839 s. Four-item GPUI polling measured 25.71 and 25.59 ms to the last observed name. |
| SHA256 / six algorithms | Repeat for 0 B, 4 KiB, 1 MiB, 100 MiB and 1 GiB took 3.22/2.76, 2.64/2.16, 3.31/9.40, 78.42/759.51 and 826.05/7706.20 ms. At 1 GiB that is about 1,240 and 133 MiB/s of input. Initial 1 GiB times were 603 and 4,206 ms. |
| 1,000 small files | Repeat storage 83 ms, duplicate finder 2.797 s, six digests per file 1.483 s. Process high-water sample 126,537,728 bytes including sorting. |
| Duplicate candidates | 256 independent files plus one alias and an overlapping input. Unique sizes hashed 0. Mostly unique hashed 16. Equal-size different content hashed 256 and yielded 0 groups. Identical data produced one group, 2,097,152 bytes hashed and 4,177,920 bytes compared. |
| Identical group stages | Enumeration 44.65 ms, grouping 0.098 ms, hashing 531.31 ms, comparisons 526.22 ms. Peak for the mixed stage process 137,109,504 bytes. |
| 100,000 real files, 101 directories | One third empty. Initial passes 5.319 and 5.301 s. Repeat passes 14.092 and 16.286 s with first nonempty batch at 30.97 and 34.99 ms. Enumeration 13.395 and 15.623 s, aggregation 696 and 662 ms. Peak 126,709,760 bytes and 126 sampled handles. |
| Real storage views | File ranking 128.22 and 120.68 ms, filter to 100 matches 13.36 and 13.07 ms, map preparation 3.01 and 2.63 ms. All items combined into Other on this distribution. |
| Synthetic views | 100 through 100,000 rows, repeat 100,000-row sorting 114 ms, filtering 15.32 ms. Skewed 100,000-row ranking 5.76 ms, 48 tiles plus Other 2.432 microseconds per layout over 10,000 iterations. General one-million-entry listing projection 592 ms. |
| Cancellation to worker exit | 1.37 ms while hashing. Duplicate and storage traversal 0.620 and 0.523 ms after initial partial results. These exclude UI polling. |
| GPUI stress | Five successive scans, each with 10,005 visible results and 12 folders. At 120 DPI dark, 0.640–0.798 s from submission through history polling. Handles 1,005 to 1,012 and threads 57 to 59, stable over the last four samples. Peak 173,068,288 bytes. Wheel input changed visible rows without a new task. |
| Coexistence | M5 copy and a 96 × 77 thumbnail completed in 304 ms while six digests were streaming, at 43,778,048 input bytes. A concurrent writer was refused. Preview also completed while a separate 1 GiB copy was running. |

## Accounting and operational limits

The NTFS test independently queried allocation. A 4,294,967,297-byte
sparse file used zero allocated bytes. A compressed 1 MiB file used
65,536 bytes, charged once across two names. A denied subtree and
junction left partial totals with unknown allocation. The [drive trial](../validation/m9/final/120-dark-4-capacity.png)
mapped a disposable folder to an unused drive letter and cross-checked
total capacity with the host. The visible fixture contributed 35 logical
and 48 allocated bytes. The unaccounted remainder includes everything
outside that mapping.

The checksum libraries are sha2 0.10.9, sha1 0.10.7, md-5 0.10.6,
blake3 1.8.9 and the existing crc32fast 1.5.6. BLAKE3 pulls in
constant_time_eq 0.6.2. MD5 and SHA1 are legacy choices. No change
to GPUI, the Rust edition or the application runtime was needed.

- Final results remain in memory up to the documented one-million-entry
  limit. An in-progress view has at most 64 rows. The tree and rankings
  become fully navigable after aggregation. Long labels may be elided
  in a row. Selected details scroll.
- Windows Shell recycling is path-based after verified handle staging.
  A hostile writer with equal access to the temporary namespace remains
  a risk. There is no permanent fallback. Restore uses the staging folder.
  Review the [recovery notes](../../README.md#advanced-tools-on-windows).
  A multi-item operation can stop partway and require a manual rescan.
- NOT RUN controlled cold-cache and frame-time profiling. File creation
  and concurrent work affect the cache. To isolate cold versus repeat
  reads, use a dedicated rebootable Windows host and retain the generated
  wide fixture across reboot before timing both passes. The published
  script measures consecutive passes without flushing caches. Use the
  stress replay for presentation profiling. No refresh-rate claim is made.
- NOT RUN exhaustive hostile races, ETW or automatic power-loss recovery.
  The original M10 boundaries and manual recovery policy remain in place.
  M7.4 indexing is still deferred.

---

## Historical checkpoint through b4c6d00 | INCOMPLETE

Windows x64 MSVC, 2026-12-19. Branch feat/m9-complete from main 9787ab5,
continuing from d26755a. Local production code tested through 430ac58.
The following observations are retained for comparison. The current gate table is above.

| Gate | Current evidence |
| --- | --- |
| Local PASS | [Build and tests](../validation/m9/completion/local.txt). All six commands in Reproduction returned zero. 107 passed, 25 ignored. Existing proc-macro-error2 future compatibility notice. |
| M9.1 PASS subset | 10,000 simple names in 17.00 ms against 100 ms. Real 10,000-file rename in 10.24 s and Undo in 10.41 s. |
| M9.2 PASS subset | Streaming hashes, typed results, manifest verification and report round trip. Locked inputs, stale replacement confirmation and cancelled export covered. FAIL full diagnostics and per-file cancellation state for unfinished entries. |
| M9.3 PASS subset | Hard links, forced collision, byte checks, keeper preflight, group ranking, collapse, cleanup rescan and injected rollback failures. FAIL full race guarantee. Shell accepts a path after handle staging. Another writer with access to the staging directory could still change that namespace. Restore uses the staging location. See README recovery notes. |
| M9.4 PASS subset | Directory tree, direct bytes, shares, breadcrumbs, strip tooltips and layout tests. FAIL full live tree. Scans publish the latest bounded preview of up to 64 rows, with complete aggregation at the end. |
| M9.5 PASS subset | M5 journal, replacement generations, cancellable merge sorting, virtual lists and shutdown cancellation. Resident results still scale with entry count. |
| Native PASS subset | [Desktop traces](../validation/m9/completion/desktop.txt) and [captures](../validation/m9/completion/). 2560 by 1440 primary, 96/120/144/192 DPI, both themes. Captured checksums, duplicates and storage maximized and at 1120 by 680 and 840 by 570 outer logical sizes. Checked journal counts 5/2/5 and maximized drill to one row. Smaller windows were captured after resizing, without replaying every action. |
| Performance PASS subset | [Release samples](../validation/m9/completion/perf.txt), three commands in Reproduction, 1 + 1 + 9 tests including repeats. Cache uncontrolled. 1 GiB SHA256 751 ms, six hashes 7.13 s. Mixed tree 1,162 rows in 3.32 s. 256 identical files in 2.01 s vs 387 ms for unique sizes. Synthetic 100k rows sorted in 102 ms and filtered in 14 ms. One cancellation took 1.85 ms to worker exit. |
| Hosted | Check the exact pushed revision with the commands below. The predecessor [passed](https://github.com/ananwanan/AnovaFiles/actions/runs/50445172057). |

At 120 DPI dark, PASS Quick Look and return, scan replacement, manifest
escape rejection, 4 GiB plus one byte cancellation and restart, keeper
change refusal, real Shell recycle, batch rename and Undo, pane move and
confirmed deletion of an isolated fixture. The traces exclude repeated
libpng profile warnings. Peak working sets are in bytes.

The first compact layout left too little space for results. The revised layout
limits details and spacing. Early startup timeouts prompted a longer desktop
settle delay. At 200% the client was below the old 650 logical pixel test
precondition. The probe now requires 621, above the compact breakpoint.
Scale was restored to 125% after testing.

### Repeat on an unlocked Windows desktop

Use fresh PowerShell, Pillow, psutil, NTFS, at least 5 GiB free and the
Release executable built below. Set the actual display scale before each
matrix run. The probe checks the DPI of both system and application.
The recycle trials send temporary copies to the Windows Recycle Bin.
Regression confirms deletion of one isolated temporary file.

```powershell
$env:M9_OUT = Join-Path $env:TEMP 'm9-next'
$env:M9_DPI = '120' # repeat at 96, 144 and 192
$env:M9_EXTRA = 'matrix'
foreach ($env:M9_LIGHT in '0','1') { python -X utf8 docs/validation/m9/desktop.py }
# At 120 DPI
$env:M9_LIGHT = '0'
foreach ($env:M9_EXTRA in 'preview','replace','manifest','large') { python -X utf8 docs/validation/m9/desktop.py }
$env:M9_EXTRA = $null
foreach ($env:M9_RECYCLE in 'changed','recycled') { python -X utf8 docs/validation/m9/desktop.py }
$env:M9_RECYCLE = $null
$env:M9_REGRESSION = '1'
python -X utf8 docs/validation/m9/desktop.py
gh run list --commit (git rev-parse HEAD) --json databaseId,headSha,status,conclusion,url
```

### Checks open at that checkpoint

- NOT RUN full filesystem matrix. On disposable NTFS volumes add compressed,
  sparse and access-denied subtrees, select overlapping roots and compare
  logical lengths and allocation with independent handle queries. Repeat
  during concurrent modification and check external sentinels.
- NOT RUN exhaustive regression. Repeat each scale with long paths, selection,
  keyboard-only focus traversal, clipboard, watcher, ZIP, search and navigation.
  Close mid-scan and reopen to inspect interrupted history.
- NOT RUN controlled cold and warm measurements. On a dedicated machine
  reboot before the first scan of 100,000 real files. Repeat without reboot,
  record process handles, working set and presentation latency during scroll,
  replacement and cancellation. Synthetic row timing does not measure frames.

---

## Historical M9.1 Batch Rename | Windows x64

Base 04aeeab, [M8 acceptance PR](https://github.com/ananwanan/AnovaFiles/pull/13).
M7.4 remains deferred. Scope and acceptance are tracked in [M9](M9.md).
See [usage and rules](../../README.md#batch-rename) and
[execution and recovery](../ARCHITECTURE.md#batch-recovery).
The editor uses the existing GPUI window and task center. Ctrl+Shift+R
already reopens a tab, so Batch Rename uses Ctrl+Alt+R.

## Checks

PASS [all six local checks](../validation/m9/checks.txt) on Rust 1.100.0
MSVC. Run docs/validation/m7/checks.ps1 in Developer PowerShell. 94 tests
passed, 23 opt-in tests ignored. The performance trials below ran separately.
The proc-macro-error2 future compatibility warning remains. Verify hosted
status against the latest commit on [Windows CI](https://github.com/ananwanan/AnovaFiles/actions?query=branch%3Afeat%2Fm9).

* PASS core rule combinations, literal and regex captures, Unicode positions,
  scopes, templates, signed numbering and overflow, invalid names, aliases,
  duplicates, dependencies, large inputs and cooperative cancellation.
* PASS native single and mixed rename, case, swaps, cycles, chains,
  hidden and long names, locks, ACL denial, stale sources and parent,
  late collision, reparse refusal, temporary collision, partial publication,
  rollback, failed restoration, session Undo, blocked Undo and replay.
  See [integration fixtures](../../crates/anova-fs/tests/batch.rs) and
  [fault tests](../../crates/anova-fs/src/operations/batch/tests.rs).
  These use disposable directories and external sentinels.
* PASS editor mapping, ZIP command refusal, single F2 routing and stale
  preview token rejection. The first full suite exposed corrupted Windows
  superscript device suffixes. Restoring the original characters fixed
  create_and_rename. A native short-name test exposed error 24. The shared
  rename buffer now reserves at least the fixed structure size.

## Native Release

PASS [eight theme and scale combinations](../validation/m9/gui.txt).
On an unlocked desktop with Python, psutil and Pillow, run
`python docs/validation/m9/desktop.py` from the repo root after a release
build. Set M9_DPI to the actual window DPI (96, 120, 144 or 192) and
M9_LIGHT to 0 or 1. The harness uses an isolated session, opens quick
rename and the editor, prefixes four mixed items with new-, checks every
name and payload, then performs session Undo and checks again. Inspect
[captures](../validation/m9/) for the header, columns, footer and buttons.
Set M9_OUT to a scratch directory to preserve checked-in evidence.

PASS with M9_RULES=1 at 192 DPI on 2048 by 1536. Inspect template output,
four duplicate conflicts, blocked Ctrl+Enter and the added second rule.
M9_REGRESSION=1 exercised tab switching, split view, single F2 rename,
move across and confirmed deletion of one generated file. Use a fresh
process environment for each trial. The M8 desktop harness at 192 DPI
passed smoke, compete and cancel. ZIP browsing, extraction, creation,
copy, search and Quick Look ran successfully. During 256 MiB extraction
the three competing requests observed 70, 172 and 229 stages.

PASS M9_COUNT=1000 with M9_CANCEL=1 at 120 DPI. After publication began,
Alt+X to observed journal removal took 37.36 ms including polling.
All names and contents matched. The first implementation counted
cancelled items as failures. After correcting accounting the
[task center](../validation/m9/120-dark-1000-cancelled.png) showed eight
restored, 992 skipped and zero failures. Earlier cancellation harness
attempts timed out on screen sampling and a system menu. Cancellation
now runs independently of the wheel trial. The eight-case matrix and
performance trials preceded this accounting-only correction.

## Performance

Single local Release trials, uncontrolled cache and background load.
Timings in milliseconds. Generate and conflict scans are separate runs
from the full in-memory plan. Run
`cargo test --release -p anova-core --locked rename::tests::scale -- --ignored --nocapture`.
The [raw output](../validation/m9/core.txt) covers reverse-ordered names
with a simple prefix. PASS the 100 ms target for 10000 names.

| Names | Generate | Conflicts | Full plan | Cancel after trigger |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 0.35 | 0.33 | 0.57 | 0.022 |
| 1000 | 2.53 | 2.00 | 7.83 | 0.126 |
| 10000 | 14.11 | 5.29 | 16.32 | 0.339 |
| 100000 | 92.81 | 66.71 | 188.16 | 3.556 |

For [real disk I/O](../validation/m9/disk.txt) run
`cargo test -p anova-fs --release --locked --lib operations::batch -- --include-ignored --nocapture --test-threads 1`.
Empty files, new- prefix, no GUI. The two-item cancellation trial
completed rollback in 515.2 microseconds.

| Files | Preview ms | Rename ms | Files/s | Undo ms |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 17.42 | 191.13 | 523.2 | 111.25 |
| 1000 | 145.92 | 1051.11 | 951.4 | 1053.82 |
| 10000 | 1369.64 | 16663.37 | 600.1 | 21399.73 |

Set M9_COUNT for the dark 192 DPI desktop trial. F2 measures a reopened
editor against a previously captured baseline. Burst measures from after
the final 40 ms typing interval to visibly changed rows. Peak working set
is the process high-water mark at preview. Apply and Undo include polling
until all names appeared and exclude subsequent content verification.

| Items | F2 ms | Burst ms | Peak bytes | Apply ms | Undo ms |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 268.12 | 215.38 | 139485184 | 103.15 | 109.35 |
| 1000 | 302.46 | 286.82 | 139395072 | 816.49 | 773.21 |
| 10000 | 677.10 | 740.22 | 139943936 | 8261.34 | 8118.39 |

Eight wheel signals per size changed visible rows. The 10000-row
observations span 116.26 to 153.02 ms including full-screen capture.
These are coarse observations. Frame pacing is unverified. The sampler
was shifted left after these runs to include status on wider desktops.

## Limits

NOT RUN power-loss recovery, other platforms, 100000 real disk entries,
exhaustive IME combinations and all possible window sizes. ETW and
exhaustive hostile races remain deferred to M10. Snapshot checks cannot
prove immutable file contents. A job holds one handle per changed item.
The most recent successful batch has one session inverse. Recovery after
a crash is manual. Preserve the journal and temporary files.

## Historical M9.2 through M9.5 observations through d26755a

The preceding M9.1 record is historical. New work starts at main 9787ab5
(PR #14, [Windows PASS](https://github.com/ananwanan/AnovaFiles/actions/runs/50441930690)).
M7.4 and M10 remain deferred. See [usage](../../README.md#advanced-tools-on-windows)
and [architecture](../ARCHITECTURE.md#m9-native-tools). Windows x64 MSVC only.

| Gate | Evidence and minimum remaining work |
| --- | --- |
| M9.1 PASS for local subset | Release scale and disk trials in [raw output](../validation/m9/advanced.txt). 10,000 simple names took 15.003 ms against 100 ms. The broad scale filter also invoked an unrelated ZIP test without ANOVA_ZIP_SCALE. [Retry with fixtures passed](../validation/m9/zip-retry.txt). Earlier recovery limitations still apply. |
| M9.2 PASS for tested subset | Six abc vectors, multi-digest manifest round trip, overwrite refusal, traversal, missing files and mismatch. Run the tools test below. |
| M9.2 FAIL full scope | No overwrite confirmation, explicit per-entry state machine or full manifest diagnostics. Add them and test locks and concurrent file replacement on NTFS. |
| M9.3 PASS for tested subset | Same-size different data, aliases, overlapping paths, retained-copy changes and mark/preflight safety. |
| M9.3 FAIL full scope | Group collapse, advanced group ranking and automatic rescan after recycling remain missing. The Shell target has a path race. Resolve it before treating cleanup as race safe. PASS real recycling and changed keeper refusal below. NOT RUN forced collisions and injected mid-group failures. Use three disposable identical files and an external sentinel, review marks, replace the keeper and confirm refusal, then rescan and validate successful recycling with an unchanged keeper. |
| M9.4 PASS for tested subset | Recursive file counts, hard-link allocation, cancellation before scanning and path filtering. Native strip selection and drilling exercised below. |
| M9.4 FAIL full scope | No live partial tree, dedicated tree widget, full breadcrumbs, tooltips or per-directory direct byte column. Add these and verify deep sparse, compressed, inaccessible and multi-root fixtures, layout invariants and capacity gaps. |
| M9.5 FAIL full scope | Resumable session with replacement generations, status and cancellation in Tasks. No persistent M5 job or incremental row batches. Sort cancellation waits for the sort. Add these and test shutdown, rapid replacement, focus traversal, keyboard-only use, repeated scans and bounded memory. |
| Native PASS subset | 192 DPI maximized, dark and light, four entries, empty selection. Inspected calculation, proportional storage and drill screenshots. Duplicate command ran on unique files. M9.1 light regression passed including Undo, pane move and confirmation on isolated fixtures. |
| Native NOT RUN remaining matrix | Current desktop reports 192 DPI. Repeat below at actual 96, 120, 144 and 192 DPI in both themes, small, normal and maximized. Include selections, long paths, errors and existing navigation, clipboard, Recycle Bin, search, preview, ZIP and watcher flows. Prior screenshots do not certify this build. |
| Performance PASS subset | [Release timings](../validation/m9/tools.txt), uncontrolled cache and concurrent workloads. 1 GiB zero-filled file via set_len took 736 ms SHA256 and 7.290 s all six. 1,000 four-byte files in 100 content groups took 1.657 s usage, 8.719 s duplicates and 5.230 s all checksums. Clone and sort of 100,000 synthetic rows took 71.2 ms. |
| Performance NOT RUN remaining matrix | Instrument stage bytes, peak memory, handle counts, first result, cancellation, frame and layout latency. Repeat the release workload on wide and deep NTFS trees with varied duplicate ratios, cold and warm cache. |
| Hosted NOT RUN at report creation | Check the final SHA using the commands below. A baseline pass does not validate this branch. |

### Reproduction

Run in Developer PowerShell from the root. The desktop probe needs an unlocked
Windows session with Pillow and psutil. Coordinates below are logical pixels
for a maximized 2048 by 1395 client at 192 DPI. Capture start first and adjust
click positions for different layouts. Check screenshots manually. Set Windows
scaling before launching. M9_DPI checks the current setting.

```powershell
cargo fmt --all -- --check
cargo check --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
cargo build --workspace --release --locked
cargo test --release --locked -p anova-core rename::tests::scale -- --ignored --nocapture
cargo test --release --locked -p anova-fs --lib disk_timings -- --ignored --nocapture
cargo test --release --locked -p anova-fs --test tools -- --include-ignored --nocapture --test-threads=1
python docs/validation/m8/scale.py
$env:M9_DPI='192'
$env:M9_OUT=Join-Path $env:TEMP 'm9verify'
$env:M9_TOOLS='panel,508,116;hash,45,214;duplicates,65,253;usage,170,253;select,920,385;drill,112,320'
foreach ($env:M9_LIGHT in 0,1) { python docs/validation/m9/desktop.py }
Remove-Item Env:M9_TOOLS
$env:M9_REGRESSION='1'
python docs/validation/m9/desktop.py
gh run list --branch feat/m9-complete --commit (git rev-parse HEAD)
```

Local PASS at 8822cb3. [Six checks](../validation/m9/local-tools.txt)
ran with 100 tests passed and 24 ignored. The existing proc-macro-error2
future compatibility notice remains. [Dark usage](../validation/m9/192-dark-4-usage.png),
[light drill](../validation/m9/192-light-4-drill.png) and
[checksums](../validation/m9/192-dark-4-hash.png) are final local captures.
The M9.1 desktop regression preceded the UTC display fix. Performance
samples preceded the last UI and selection changes.

### Shell follow-up at 2a38fa1

PASS [local suite](../validation/m9/sta-checks.txt) including a release
retry after the GUI trial released the executable (Windows error 5).
The first real cleanup attempt failed before mutations with RPC_E_CHANGED_MODE
on a GPUI worker. One fresh thread per Shell job now permits STA initialization.

PASS at 192 DPI dark. Three independent 16-byte copies, Keep first,
[review](../validation/m9/192-dark-4-review.png), then [confirm](../validation/m9/192-dark-4-recycled.png).
Only copy1 remained, with original bytes. Changing copy1 after review
[refused execution](../validation/m9/192-dark-4-changed.png) before the
first recycle. External sentinel unchanged. The probe checks the source
directory and Shell result, not restoration from the Recycle Bin.

Run from a fresh Developer PowerShell on the desktop described above.

```powershell
$env:M9_OUT=Join-Path $env:TEMP 'm9recycle'
foreach ($env:M9_RECYCLE in 'changed','recycled') { python docs/validation/m9/desktop.py }
```

### Final local revision f56c61b

PASS [six local checks and four isolated probes](../validation/m9/verified.txt).
The extra probes use a maximized 192 DPI dark window. Run from a new
PowerShell session on the desktop above. Allow over 5 GiB free in TEMP.
The manifest case creates an NTFS directory junction inside the fixture.

```powershell
$env:M9_OUT=Join-Path $env:TEMP 'm9extras'
foreach ($env:M9_EXTRA in 'preview','replace','manifest','large') { python docs/validation/m9/desktop.py }
```

- [Quick Look](../validation/m9/192-dark-4-quick.png) displayed README and
  Escape returned to the results. Inspect the screenshot as well as the JSON.
- [Replacement](../validation/m9/192-dark-4-replace.png) switched from hashing
  to storage analysis. The exported five rows contained no stale digests.
- [Manifest](../validation/m9/192-dark-4-manifest.png) matched one regular
  file and rejected a parent escape, a junction escape and a missing file.
- [Cancel](../validation/m9/192-dark-4-cancelled.png) and
  [restart](../validation/m9/192-dark-4-large.png) exercised a 4 GiB plus
  one byte file. The JSON length and digest width passed. Process peak
  working set was 168255488 bytes in this trial. The trial does not measure
  cancellation latency. An earlier task center trial showed live hashing,
  cancellation from Ctrl+J and Cancelled on reopening.

## 2026-12-20 hosted follow-up

PASS for merge ab37d2af79eaea8d79e84f56f441d22e18275a504f69924753a095058f083cb8.
[Windows push run 50623707319](https://github.com/ananwanan/AnovaFiles/actions/runs/50623707319)
completed successfully. The merge tree matches 176f629. This resolves the
hosted check left open at capture for M9. Recheck Phase A independently.
