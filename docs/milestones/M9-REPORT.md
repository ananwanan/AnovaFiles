# M9.1 Batch Rename | Windows x64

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
