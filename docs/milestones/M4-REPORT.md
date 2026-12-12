# M4 validation on Windows

**Open for review.** Do not use this report as a release sign-off.
[Stage plan](M4.md) · [design](../ARCHITECTURE.md#m4-platform-ownership) ·
[raw files and captures](../validation/m4/).

Windows 11 x64 MSVC, VS 2026, pinned Rust 1.100.0, GPUI 0.2.2 and
gpui-component 0.5.1. Local D: fixtures, Release GUI, disposable
process-local LOCALAPPDATA and native keyboard and pointer injection.
No other OS was tested. Main 519f794 was verified before coding.

## Acceptance register

| Stage and check | Result | Evidence or reproduction |
|---|---|---|
| 0 Base CI, pinned dependencies and HWND ownership | PASS | [Main Windows run](https://github.com/ananwanan/AnovaFiles/actions/runs/48981773751), backend inspection, runtime clipboard, menu and OLE trials |
| 0 M3 baseline, enumeration, retention and selection investigation | PASS | Measurements below and M3-REPORT. Overlapping runs are not a controlled comparison. |
| 1 Visible nonrecursive watches, coalescing, create, write burst, rename, remove and cancellation | PASS | native_changes_follow_the_visible_generation, two-lane tests and [live refresh](../validation/m4/m4-gui-live.png) |
| 1 Generation checks, selection reconciliation, operation refresh, split and session | PASS | Worker and projection tests, four-scale transfers and external changes in the Shell trial |
| 1 Forced overflow, disappearance while watching, network disconnect and exact scroll/focus under sustained writes | NOT RUN | No event buffer in this adapter. On an isolated share, churn names while scrolled and selected, disconnect then reconnect, verify rescan or notice and F5 recovery. |
| 2 Shell directory, association, executable, drive icons and DPI | PASS | native_icons, four-scale captures and [loaded window](../validation/m4/m4-gui-smoke.png) |
| 2 Visible scheduling, bounded LRU, deduplication, placeholders, handle release | PASS | Resource trials, code inspection and corrupt PNG icon fallback. Process handles are not a per-provider leak proof. |
| 2 Shortcut-specific and custom association change tests | NOT RUN | Compare a custom .lnk and changed association against Explorer after F5. |
| 3 Explorer copy and cut both directions | PASS | [Shell results](../validation/m4/result-shell4.txt). Used Explorer's folder and item COM verbs and AnovaFiles keyboard shortcuts. Checked contents and source presence. First Explorer keyboard automation did not paste reliably. |
| 3 Unicode, malformed payloads, lock, stale replacement, cancellation and partial task results | PASS | drop_list_round_trip including an unpaired surrogate and every truncated prefix, [contention](../validation/m4/result-board.txt), clipboard_partial_and_collisions |
| 3 Million-path system clipboard and replacement during a running partial cut | NOT RUN | Repeat with isolated paths below and above 64 MiB. Replace the clipboard while the conflict is open and confirm it survives. |
| 4 Classic single/multi menu binding, message routing and keyboard invocation | PASS | shell_binds_single_and_multiple_file_selections populated both menus and queried CF_HDROP. [Shift+F10](../validation/m4/m4-gui-classic.png) is cropped to the app bounds. |
| 4 Pointer coordinates at every DPI, third-party owner drawing, fallback after handler failure | NOT RUN | Compare pointer positions and submenus with Explorer. Shift+right-click opens app commands. The modern Explorer menu is outside scope. |
| 5 Explorer bidirectional drag, copy, move and source retention | PASS | [Default](../validation/m4/result-drag.txt) moved out and copied in. [Ctrl out and Shift in](../validation/m4/result-dragmod.txt) copied out and moved in. Each direction checked both endpoints. |
| 5 Pane copy, Shift move, tab copy, conflict and Escape | PASS | [Internal](../validation/m4/result-internal.txt), [cancellation](../validation/m4/result-cancel.txt), [conflict](../validation/m4/m4-gui-dropconflict.png) |
| 5 External Escape during a modal drag, virtual files and alternate providers | NOT RUN | Drag a disposable file out and cancel before release. Only native file lists are supported. |
| 6 Virtual grid, thumbnail, corrupt image, icon fallback, per-pane persistence and session recovery | PASS | [Grid](../validation/m4/m4-gui-grid.png), session JSON check and native_roundtrip_and_interrupted_stage. Old v1 files default to Details. |
| 6 Oversized image, blocked decoder and repeated in-place thumbnail replacement | NOT RUN | In an isolated VM replace an image while scrolling, test huge dimensions and stall a provider. Verify fallback, invalidation and UI input. |
| 7 Recycle safety, COM scope, cancellation and shutdown | PASS | All 16 operation tests including opt-in recycle, cross-volume, locks, ACLs, links, conflict and cancellation. Recycle checks non-following metadata after IFileOperation. No permanent fallback. |
| 7 Directory and tab stress, immutable selection scope | PASS | Resource data below, snapshot_excludes_later_arrivals. No metadata or durability guarantees beyond M2. |
| 7 Local commands | PASS | [Exit codes](../validation/m4/m4gates.txt). 33 default tests passed, nine ignored. Release relink initially hit Windows error 5 while the GUI held the executable. Closed the test instance and reran successfully. Existing proc-macro-error2 warning remains. |
| 7 Hosted PR head | NOT RUN | At report commit time. Use the [current PR checks](https://github.com/ananwanan/AnovaFiles/pulls?q=head%3Afeat%2Fm4) as the authority. |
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
