# Measuring Windows browsing and resource use

Run from the workspace root in x64 Developer PowerShell 7.2 or later. Use Release builds,
a local NTFS scratch area, 64-bit Python 3.11 or later with psutil and Pillow,
and the Windows trace tools. Reserve the desktop for the trials. Avoid
concurrent builds, indexing benchmarks and DPI changes during timed runs.
The [M10 report](milestones/M10-REPORT.md) gives the reference system,
revision, desktop timings, soak checkpoints and actual limitations.

```powershell
cargo build --workspace --release --locked
cargo test --release --locked -p anova-core --test large_views -- --ignored --nocapture
python -B -X utf8 -u docs/validation/m10/browse.py --desktop
python -B -X utf8 -u docs/validation/m9.6/scale.py 100 1000 10000 100000 500000 1000000
python -B -X utf8 -u docs/validation/m10/features.py
python -B -X utf8 -u docs/validation/m10/frames.py
python -B -X utf8 -u docs/validation/m10/idle.py
./docs/validation/m10/mixed_io.ps1 -Seconds 300
python -B -X utf8 -u docs/validation/m10/soak.py --seconds 300
```

The optional [stress workflow](../.github/workflows/windows-stress.yml)
keeps benchmarks out of normal review checks. It requires a disposable
Windows x64 runner labelled `anova-test` for interactive or eight-hour jobs.
Use the local commands above while the manual workflow is awaiting
registration on the default branch or there is no matching runner.
The ordinary desktop workflow assumes an unlocked session. Use dedicated
local runs for cross-machine comparisons. Creating and deleting a million
NTFS files can take much longer than enumerating them.

The owner deferred the 1,800, 7,200 and 28,800 second trials on 2026-12-27.
To reproduce one separately, pass its duration to `soak.py --seconds`.
The test asks Windows to stay awake on its thread until cleanup, without
changing the power plan. Keep the desktop unlocked at a fixed scale.
The log separates elapsed time from UTC, records the longest loop gap,
and includes an explicit post-exit verification. A checkpoint alone
cannot establish a successful shutdown.

## Synthetic projections

[Five samples per size and metric](validation/m10/projections.txt) cover
shuffled Unicode entries. These are in-memory CPU timings. For five samples
the upper nearest-rank percentiles equal the maximum. Timings below a
microsecond are sensitive to clock resolution and harness overhead.

| 1,000,000 generated rows | c0fee67 median ms | 8ba9ddd median ms |
|---|---:|---:|
| Name order | 5678.905 | 1700.356 |
| Size order | 3682.466 | 1378.592 |
| Filter | 636.788 | 240.927 |
| Select all | 0.0017 | 0.0015 |
| Select a 500,000-row range | 444.6458 | 0.0009 |

Large ranges now reuse the order map with a half-open interval. Edits
store only additions and exclusions. The improvement applies to taking
the selection. Enumerating selected paths for an operation still costs
work on a worker. Small ranges materialize to avoid retaining a large
backing map across suspension. Filtering reuses the sort key instead of
lowercasing matching names twice. Sort-only differences also reflect
uncontrolled machine load. Do not attribute their full ratio to code.
A completed-view selection budget of 5 ms for these million-row actions
would have caught the original range stall with ample timing margin.

## Real files and SQLite

[Query plans, counts and timings](validation/m10/index.txt) include a
separate synthetic trigram comparison and six real datasets. The real
test uses up to 1,000 files per folder. It requires one identical native
result for each of 25 exact and 25 substring queries at each size. The
following columns are milliseconds. The last column times one real add
and incremental reconciliation.

| Files | Initial build | Exact P50 / P95 / P99 | Substring P50 / P95 / P99 | Add |
|---:|---:|---:|---:|---:|
| 100 | 57.785 | 2.890 / 7.134 / 7.433 | 3.511 / 8.372 / 10.973 | 8.766 |
| 1,000 | 66.427 | 3.039 / 4.936 / 5.980 | 3.720 / 5.817 / 6.271 | 14.213 |
| 10,000 | 1023.155 | 3.409 / 11.014 / 12.711 | 4.502 / 8.455 / 10.147 | 8.700 |
| 100,000 | 8192.176 | 2.598 / 3.624 / 3.757 | 4.588 / 18.576 / 27.962 | 4.199 |
| 500,000 | 43176.523 | 4.233 / 38.856 / 42.392 | 4.176 / 6.010 / 6.016 | 3.979 |
| 1,000,000 | 288436.784 | 15.584 / 32.380 / 52.985 | 3.517 / 7.453 / 9.957 | 6.751 |

At one million files the recursive medians were 9532.246 and 1378.787 ms.
Exact queries ran first, during other NTFS stress and builds. The later
substring pass benefited from warmer caches. Each pair used identical
fixtures. These results do not predict uncached storage or network shares.
Initial throughput was 3,467 files/s. Rebuild took 154.276 s, cancellation
1.248 ms after the checkpoint and reopen 4.011 ms. The checkpointed DB
occupied 320,708,608 bytes. The child peaked at 34,054,144 working-set
bytes and 24,043,520 sampled private bytes. A local follow-up threshold
of 50 ms P95 per indexed query and 100 ms for an isolated add or scan
cancellation is appropriate for this test. These are regression budgets,
not response promises for a busy writer.

The 100,000-row synthetic comparison measured 17.949 ms median for
a substring scan and 0.253 ms for FTS5. File size grew from 5,500,928
to 13,828,096 bytes. Exact and prefix plans use by_name, extensions
use by_extension and eligible substrings enter through the FTS5 virtual
table. Retain the 16 MiB writer page-cache setting, single writer,
FULL synchronization and 2,048-page WAL checkpoint policy. The first
512 rows and subsequent 4,096-row transactions amortize commits.
Rebuild and reclamation can still cause substantial write amplification.
Reclamation deletes 1,024 unreachable rows per step. No measured UI stall
was traced to a foreground SQLite call. [Index lifecycle](INDEXING.md)
describes invalidation, fallbacks and recovery.

## Real directory browsing

The [flat directory trial](validation/m10/browse.txt) populated a single
NTFS folder up to one million entries, with three full-stream trials at
each of six sizes. At one million the median first worker batch arrived
in 0.366 ms. Enumeration took 577.939 ms (1.73 million entries per second)
and the sorted projection took 847.585 ms from request. Switching away
took 0.181 ms and superseding a request took 0.128 ms at the median.
The worker harness checked counts, ordering and cancellation. Peak working
set for that process was 413,458,432 bytes, peak sampled private memory
422,514,688 bytes. This excludes the interactive children.

An initial build under CPU and disk contention failed at 175.818 ms P95
and produced no completed view during scrolling. Each incoming batch
could trigger a growing projection. Change 909b83f limits initial previews
to four batches of 512 entries and retains the old view on refresh until
the new generation is ready. The final ordering is computed on a worker.
The real desktop trial below ran both binaries serially against the
same files. Each received continuous input for 20 seconds.

| One million physical files | Before | After |
|---|---:|---:|
| Window visible, ms | 662.43 | 613.75 |
| Populated callback, ms | 1046.19 | 884.12 |
| Complete projection painted, ms | 16756.26 | 1762.14 |
| Paint intervals P50 / P95 / P99, ms | 5.698 / 12.196 / 14.513 | 6.464 / 13.235 / 15.511 |
| Largest interval, ms | 256.49 | 30.01 |
| Peak working set, bytes | 583,499,776 | 531,709,952 |
| Child CPU during input, s | 14.56 | 12.91 |

The final projection appeared about 9.5 times sooner. P95 increased
by 1.039 ms and remained below the limit. The long stall disappeared
in this sample. Keep a five-second full-view regression budget on this
reference host for a warmed million-file directory. The pair measures
the aggregate candidate changes. File creation, the first run and the
OS cache can affect the second. No physical cold-cache claim is made.

## Desktop tracing

The Windows [private ETW logger](https://learn.microsoft.com/en-us/windows/win32/etw/configuring-and-starting-a-private-logger-session)
records GPUI paint callbacks in an isolated process only when
`ANOVA_TRACE_PAINT=1`. The controller decodes the ETL with tracerpt.
The provider is `72616a68-2a17-48c6-8390-9b570a8aaab7`.
An event carries empty, loading or ready state and wall-clock time.
Use the payload for matching the input interval and ETW timestamps
for consecutive paint periods. The former avoids a private-session
clock offset. Require successful stop, zero events and buffers lost,
at least 20 intervals per second and a fully populated final view.
Reject a wall clock drift over 100 ms or an ETW span exceeding the
monotonic input interval by more than 100 ms.
Fail P95 at or above 33.3 ms while scrolling. Paint periods include
cadence and input pacing. They do not measure compositor presents,
GPU time or physical display latency.

For a paired comparison set `ANOVA_BROWSER_BASELINE` to an older
trace-enabled executable before invoking `browse.py --desktop`.
The script reads the same fixture before each trial. The initial
process and repeat processes have separate launch and populated times.
Do not label a fresh process as a cold disk. No cache purge was used.
The GUI now sends up to 2,048 preview entries and skips intermediate
refresh batches, avoiding thousands of UI notifications, map insertions
and duplicate path lookups. The worker still reads the full folder.
This bounds temporary selection and indexing work on the UI thread.

## Resource ownership review

| Resource | Lifetime, bound or release point |
|---|---|
| UI and subscriptions | Window owns lanes and subscriptions. Editor entities are reused. Suspended panes release full projections. Only ten closed layouts are retained. |
| Enumeration and watcher | Two lanes, one pending replacement each, four queued events per lane. Pane ID and generation reject obsolete work. Watch handles are retargeted on navigation. |
| Selections | Shared snapshots survive job submission. Large intersections and stale disposal run on the executor. Each lane awaits one reconciliation. |
| Preview and artwork | Prefix cache accounts for 128 MiB or 256 records. Artwork queue holds 96 requests and eight results. Cached pixel budget is 48 MiB. Decoder memory and GPUI textures are separate. |
| Search and SQLite | Result caps of 50,000 hits or 32 MiB. Scoped statements and readers, one writer lease released before channel disconnect. WAL and SHM belong with the DB. |
| Archive streams | Job-owned handles and decoder buffers. Catalog capped at 32,768 entries and 8 MiB of names. Advanced dictionaries capped at 128 MiB. Release stages through verified handles. |
| Shell and UI Automation | Dedicated menu STA, scoped native resources and COM interfaces, subclass teardown on HWND destruction. Automation snapshots contain up to 17 local file rows. |
| Writes and history | Eight queue slots, cancellation tokens, coalesced progress, 32 persisted summaries and 12 outstanding recovery records. |

Compare steady samples after warmup, post-cycle plateaus and high-water
marks. Allocator retention, cache residency and peak working set alone do
not prove a leak or prove its absence. A rising GDI, USER, thread or handle
trend across identical cycles warrants investigation even if private bytes
are flat. A sampled peak can miss short-lived allocations. Review
[architecture](ARCHITECTURE.md), [archive bounds](ARCHIVES.md) and
[recovery](RECOVERY.md) for remaining limits.

For compression, extraction, preview, SHA-256, duplicate scanning,
storage analysis and cancellation see [feature measurements](validation/m10/features.md).
They report the first observation and 100 repeats for each of 25 metrics.
The harness verifies archive and file contents and requires scratch cleanup.
Retaining the stage flush before verification and publication prioritizes
write reliability. Archive and SQLite operations remain on workers.
