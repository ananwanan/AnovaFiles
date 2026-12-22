# M7 Windows search acceptance

**Index deferred by the maintainer, non-blocking for M8.** Recursive search is implemented. Everything is optional and only
prioritizes traversal. SQLite indexing is deferred. The roadmap index
criterion remains unaccepted. No M8 work or new dependency is included.

## Gate evidence

Windows 11 Pro 26300, Intel Core i5-12600KF, Windows x64 MSVC, Rust 1.100.0.
See [reproduction instructions](../validation/m7/README.md).

* PASS baseline. Fetched main 2270040 matched the M6 delivery tree.
  [M6 report](M6-REPORT.md), [delivery CI](https://github.com/ananwanan/AnovaFiles/actions/runs/49291188263)
  and [merge CI](https://github.com/ananwanan/AnovaFiles/actions/runs/49299013781)
  passed. Local baseline passed all six commands, 52 tests and 16 ignored.
* PASS M7.0. Saturated four-event queue, 500 replacements, stale IDs,
  immediate cancellation, drop, batch size and both retention caps.
* PASS M7.1. Temporary empty and nested trees, long Unicode paths, hidden
  pruning, junction cycle and root rejection, access denial, disappearing
  files, glob, case, size and time equality. Snapshot checks rejected
  changed, renamed and removed files. See [provider tests](../../crates/anova-fs/tests/search.rs)
  and [operation tests](../../crates/anova-fs/tests/operations.rs).
* PASS M7.2 tested subset. The desktop run found two identically named
  files under distinct parents, previewed North, dismissed a native
  [Shell menu](../validation/m7/120-shell.png), cancelled
  [recycle](../validation/m7/120-recycle.png) and
  [permanent](../validation/m7/120-permanent.png) prompts, renamed only
  North, checked both file contents, verified [invalidation](../validation/m7/120-renamed.png),
  [reran](../validation/m7/120-rerun.png), opened [South](../validation/m7/120-locate.png)
  and [returned to browsing](../validation/m7/120-return.png).
  Headless tests used a private window station for native UTF-16 including
  an unpaired surrogate, exercised copy and cut snapshots, confirmed
  permanent deletion in a fixture and ran the separate local recycle test.
* PASS M7.3 hybrid. Everything 1.5.0.1424b responded on the default
  endpoint. The live fixture returned a child hint. The missing class and
  malformed responses produced no priorities. Recursive tests passed with
  hints enabled and disabled. See [design and licensing](../ARCHITECTURE.md#everything-and-persistent-indexing).
  No claim of faster completion. The opt-in path still scans the entire
  reachable tree up to the configured limits.
* NOT RUN M7.4 index build, invalidation, migration, rebuild, removal or
  recovery. There is no persistent index. Reconsider after measuring
  repeated cold nested searches and validating recovery and privacy.
* M7.5 local checks and concurrent load are recorded below. The
  [early UI revision](https://github.com/ananwanan/AnovaFiles/actions/runs/49302851822)
  passed hosted Windows CI. Verify the exact delivered SHA in
  [branch runs](https://github.com/ananwanan/AnovaFiles/actions/workflows/windows.yml?query=branch%3Afeat%2Fm7).
  A prior workflow does not establish the status of a later commit.

## Final local checks

PASS [all six commands](../validation/m7/checks.txt) for implementation
`08594c0`. 60 tests passed, 19 ignored by default. The existing
proc-macro-error2 future incompatibility warning persists. The lockfile,
toolchain and LICENSE are unchanged. [Additional trials](../validation/m7/extras.txt)
covered native clipboard isolation, recycle, the live IPC endpoint and
recursive tests with hints enabled.

## Native interaction

| Scale | Results | Preview | Modal | Split |
| --- | --- | --- | --- | --- |
| 100% | [96](../validation/m7/96-hits.png) | [Quick Look](../validation/m7/96-quick.png) | [Rename](../validation/m7/96-rename.png) | [Panes](../validation/m7/96-split.png) |
| 125% | [120](../validation/m7/120-hits.png) | [Quick Look](../validation/m7/120-quick.png) | [Rename](../validation/m7/120-rename.png) | [Panes](../validation/m7/120-split.png) |
| 150% | [144](../validation/m7/144-hits.png) | [Quick Look](../validation/m7/144-quick.png) | [Rename](../validation/m7/144-rename.png) | [Panes](../validation/m7/144-split.png) |
| 200% | [192](../validation/m7/192-hits.png) | [Quick Look](../validation/m7/192-quick.png) | [Rename](../validation/m7/192-rename.png) | [Panes](../validation/m7/192-split.png) |

PASS [scale trials](../validation/m7/dpi.txt) with the original 120 DPI
restored. At 125% [Stop](../validation/m7/120-stop.png) retained 1,537
delivered entries. [Empty](../validation/m7/120-empty.png) scanned 7,006,
and a missing root [failed](../validation/m7/120-error.png). With a deep
fixture the 50,001st match caused [truncation](../validation/m7/120-truncated.png).
A glob plus extension returned two rows and a [depth warning](../validation/m7/120-partial.png).
[Size sorting](../validation/m7/120-sorted.png) retained selection.
[Ctrl+F](../validation/m7/120-filtered.png) filtered the displayed rows.
The long 125% trial sampled peaks of 162,205,696 private bytes, 67 threads
and 1,370 handles. Short trials at other scales involved different actions.

## Release measurements

One flat temporary directory, every 25th filename a hit. OS caches
uncontrolled. The worker and desktop measurements used separate processes.
Times are milliseconds. Cancellation includes a replacement request
finishing against an empty directory. Each row includes 500 replacement
cycles after first delivery. Measurements precede the final IPC test seam.

| Entries | First | Total | Entries/s | Cancel | Payload B | Peak private B | CPU % | Threads / handles |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [10,000](../validation/m7/10000.json) | 0.321 | 8.50 | 1,176,900 | 0.160 | 124,000 | 1,531,904 | 244.4 | 6 / 76 |
| [100,000](../validation/m7/100000.json) | 0.296 | 77.21 | 1,295,094 | 0.135 | 1,240,000 | 2,727,936 | 104.4 | 6 / 70 |
| [1,000,000](../validation/m7/1000000.json) | 0.270 | 774.35 | 1,291,414 | 0.140 | 12,400,000 | 15,015,936 | 99.4 | 6 / 70 |

Peak samples cover the worker test including replacements. CPU is process
time divided by wall time between external markers, one core at 100%.
The first two estimates are especially noisy due to coarse CPU accounting
and marker scheduling. The 10k reading is unsuitable for capacity planning.
Private bytes at cycles 1 and 500 were unchanged within each trial
(1,482,752 / 1,601,536 / 2,899,968 respectively). Threads stayed at six.
The million-entry test went from 69 to 70 handles. Short samples do not
establish leak freedom.

| Entries | Render intervals | P50 | P95 | P99 |
| ---: | ---: | ---: | ---: | ---: |
| 10k | 3 | 6.53 | 11.68 | 11.68 |
| 100k | 15 | 5.65 | 15.90 | 17.22 |
| 1M | 87 | 16.20 | 17.19 | 17.61 |

The 1M P95 exceeded a 16.67 ms frame target. These are GPUI render-call
intervals with trace overhead. Very small samples are descriptive only.

## Combined load

PASS [separate release worker trial](../validation/m7/concurrent.txt). It
created a fresh million-file directory. From the start of browsing,
first delivery took 1.31 ms while the 1 GiB copy was running. The
6000 by 4000 PNG preview arrived at 246.92 ms with 113,130 entries
scanned. The search finished in 1.721 s with 1,180 hits and zero errors.
The sorted browser view finished in 2.260 s. The copy task completed
and its output size matched. This measures overlapped workers, not GPU
presentation. File creation and other host activity can affect timings.

## Limits and prior failures

* FAIL in early trials, corrected and rerun. A stale folder watcher replaced
  the results, Enter raced text composition and dismissing a Shell menu
  invalidated selection. Search projection now drops the old watcher,
  Enter waits one frame and menu dismissal is distinct from invocation.
  The short startup delay also failed at 100% under load. The harness now
  waits for a visible app window.
* BLOCKED for full roadmap indexing acceptance until the deferred design is
  justified, implemented and tested. This does not block recursive use.
* NOT RUN on other operating systems, cold-cache or network benchmarks,
  hung-server injection, long-duration leak testing, every IME, opening a
  result in a third-party editor or invoking arbitrary Shell extensions.
  Metadata comparisons cannot detect all replacements or eliminate races.
  Clipboard tests did not replace the interactive user's clipboard.

## M7.6 Search interaction closeout

* PASS base d7411d6 [Windows CI](https://github.com/ananwanan/AnovaFiles/actions/runs/49565445927).
* PASS local implementation db7e49c. [Check summary](../validation/m7/closeout.txt)
  covers all six commands, 61 passed, 19 ignored. The existing
  proc-macro-error2 warning remains.
* PASS Windows Release at 120 DPI. [Two hits](../validation/m7/120-closeout-hits.png)
  remained visible after [invalid extension](../validation/m7/120-closeout-invalid.png).
  Enter in Extension submitted [the correction](../validation/m7/120-closeout-valid.png).
  Locate [selected North/needle.txt](../validation/m7/120-closeout-locate.png).
  [Quick Look](../validation/m7/120-closeout-preview.png) confirmed North.
  See [reproduction](../validation/m7/README.md#m76-interaction-trial).
* NOT RUN for this revision: hosted CI, the other three scales, Enter in
  the remaining five fields and the million-entry performance rerun.
  Use the existing scale and timing procedures and submit each field
  individually. Run the Windows workflow on the delivery branch.
* DEFERRED by the maintainer. M7.4 is unverified and does not block [M8](M8.md).

## Follow-up, 2026-12-22

The opt-in SQLite provider now covers explicit roots, recursive watcher reconciliation and shared filename matching. The original M7.4 deferral describes the earlier release only. See [M9.6 evidence](M9.6-REPORT.md).
