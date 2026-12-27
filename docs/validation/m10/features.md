# M10.1 — Archive, preview and file analysis workers

PASS for all 25 measurements and their correctness checks across
2,525 observations. The slowest P95 was 2.74 s for 1,000-file
duplicate scans. Cancelling an active checksum reached worker exit in
16.23 ms at P95. A burst of 500 preview submissions took 9.85 ms at
P95. The corresponding latest result arrived within 253.63 ms at P95,
including debounce. These are worker timings on this configuration.

## Measurement

The [release workload](../../../crates/anova-fs/tests/feature_perf.rs)
and [runner](features.py) were introduced in e159a25 and corrected in 8b779f7. Run from the
checkout root with Cargo, Python 3.11+ and psutil on local NTFS.

```powershell
python -X utf8 -B docs/validation/m10/features.py --runs 100
```

2026-12-27, Windows 11 Pro build 26300, x86_64-pc-windows-msvc,
Rust 1.100.0, Python 3.14.7, psutil 7.2.2, Intel Core i5-12600KF
(10 cores, 16 logical processors), 31.8 GiB usable RAM, local C:
temporary files. The machine was shared with other Windows workloads, including
a concurrent M10 Release build. The [observations](features.json)
include chronological nanosecond values and the test executable SHA-256.

Times below are milliseconds measured with Rust `Instant`. Each row
has one initial observation followed by 100 repetitions in the same
process. Percentiles use nearest ranks 50, 95 and 99 of the 100 repeats.
Input generation pre-populates the file cache and extraction uses a fresh
output directory each time. No system cache was flushed. These initial
observations measure first use of each case on this host. They cannot
establish a cold-disk baseline.

| Workload | Files or requests | First | P50 | P95 | P99 |
|---|---:|---:|---:|---:|---:|
| ZIP list | 10 | 0.366 | 0.407 | 0.617 | 0.734 |
| ZIP create | 10 | 9.117 | 8.706 | 12.775 | 15.554 |
| ZIP extract | 10 | 40.630 | 36.248 | 50.285 | 62.330 |
| ZIP list | 100 | 0.383 | 0.424 | 0.722 | 0.962 |
| ZIP create | 100 | 33.817 | 43.178 | 83.800 | 109.475 |
| ZIP extract | 100 | 353.716 | 388.757 | 578.955 | 1476.612 |
| 7z list | 10 | 0.733 | 0.512 | 1.232 | 1.816 |
| 7z create | 10 | 14.446 | 11.153 | 18.543 | 24.209 |
| 7z extract | 10 | 69.580 | 35.995 | 108.382 | 155.477 |
| 7z list | 100 | 0.413 | 0.436 | 0.790 | 1.701 |
| 7z create | 100 | 88.478 | 64.025 | 107.485 | 301.298 |
| 7z extract | 100 | 415.231 | 326.147 | 470.688 | 492.160 |
| RAR5 list | 1 | 0.466 | 0.300 | 0.425 | 0.493 |
| RAR5 extract | 1 | 4.856 | 4.523 | 6.666 | 7.421 |
| SHA-256 | 100 | 110.399 | 100.462 | 127.924 | 143.806 |
| Duplicate scan | 100 | 147.775 | 149.302 | 183.706 | 262.407 |
| Disk usage | 100 | 3.704 | 3.976 | 5.108 | 5.874 |
| SHA-256 | 1000 | 1189.504 | 847.549 | 2306.297 | 2944.865 |
| Duplicate scan | 1000 | 1651.210 | 1282.359 | 2743.192 | 4244.622 |
| Disk usage | 1000 | 22.347 | 22.188 | 48.229 | 82.325 |
| Preview enqueue | 1 request | 0.0062 | 0.0083 | 0.011 | 0.015 |
| Preview reply | 1 request | 118.424 | 108.176 | 118.846 | 136.875 |
| Preview enqueue | 500 requests | 0.130 | 0.133 | 9.846 | 11.780 |
| Preview reply | 500 requests | 232.336 | 163.281 | 253.623 | 341.245 |
| Cancel SHA-256 | 1 | 15.339 | 10.058 | 16.227 | 23.926 |

## Cases and correctness checks

- ZIP and 7z used 10 × 4 KiB or 100 × 64 KiB regular files. Adjacent
  files were independent equal-content pairs with deterministic repeated
  ASCII lines. These inputs are highly compressible. ZIP used Store.
  7z used solid level 1 and creation includes the production read-back
  check. RAR5 used the bundled [libarchive fixture](archives.json)
  containing one 29-byte file. The RAR measurements cover reading
  and extraction. They do not exercise an external commercial encoder.
- The archive timings include queue submission through terminal result
  for creation and extraction, and direct `Snapshot::open` for listing.
  The worker ran without a desktop owner. Listing checks cover format,
  member count and expanded bytes. For every extraction all filenames,
  file counts and contents must match. The stage flushes before final
  validation and at publication remain in place.
- SHA-256, duplicate scanning and disk usage each operated on 100 and
  1,000 regular 4 KiB files including discovery. The trial checked every
  checksum and path, the number of hashed bytes, all expected duplicate
  pairs and full comparison byte counts, root size, file count and
  completeness. No duplicate was deleted.
- Preview measured enqueue time and the interval from the beginning of
  submission to delivery of the latest request on the real bounded
  lane. One and 500 requests for the same 3 MiB ASCII file exercised
  cancellation, debounce and a 2 MiB text limit. The first returned
  serial had to match the last requested serial and report truncation.
- Cancellation used a 64 MiB checksum source. The timer started once
  at least 1 MiB had entered the hash loop and covered setting the
  cancellation flag through joining that worker. The returned row had
  to be cancelled with an empty digest. A preliminary probe incorrectly
  expected a cancelled row from the strict batch API, which returns an
  error for incomplete batches. The full measured rerun used the
  interactive checksum API, matching the UI. The original in-progress
  run was stopped after this diagnosis. No initial probe values are
  included.

## Reading these results

The archive browser's 7z decoder reuses a 64 KiB stream buffer per
visit. The classic ZIP decoder uses bounded 64 KiB chunks. Holding
one stage per planned output means handle counts also depend on the
member count. The workload verifies content after publication outside
the timed region. For small files the fixed setup costs can dominate.

Checksum and duplicate jobs include the cost of reopening the parent
chain, verifying identity and checking the live name again after a
read. Each active hash uses a 256 KiB buffer. Each exact pair comparison
uses two 128 KiB buffers and reopens both candidates. Storage accounting
can aggregate the discovery rows without hashing or comparing bytes.
These measurements do not isolate codec or digest throughput.

## Process envelope

The process completed in 468.575 s excluding compilation, with 366.375 s
of sampled CPU time. This averages 78.2% of one logical processor or
4.89% of the 16-thread machine. The process peak working set was
80.51 MiB. Observed maxima were 104.07 MiB private bytes, 274 handles
and nine threads. The launcher polled the worker process at nominal
20 ms intervals. Brief peaks and CPU use between the last sample and
exit may be missed. The scratch directory was empty after exit.

Individual timed intervals exclude fixture setup and independent output
checks. The process envelope includes those costs. These headless results
are independent of UI frame, index and six-scale browsing measurements.
