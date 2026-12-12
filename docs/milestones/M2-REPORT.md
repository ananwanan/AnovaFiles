# M2 Windows acceptance report

## Decision

**PASS for the tested M2 functionality on Windows x64.** The functional
revision [b79fd3a](https://github.com/ananwanan/AnovaFiles/commit/b79fd3a02c774830347dbf63c7d6c0b121989655d15312eb3865e5e244a046b3)
passed hosted validation. The following source cleanup at `2ae7fe0` only
groups module exports and normalizes line endings. Local locked checks and
the paired benchmark also passed after cleanup. The PR checks are the
authority for the final branch tip. M3 entry requires those checks to pass.
This report covers M2 only. See the [milestone](M2.md) and
[design](../ARCHITECTURE.md#m2-file-operations) for scope and behavior.

## Build and tests

Windows 11 Pro build 26300, Visual Studio 2026 Enterprise, SDK 10.0.26100.0
x64 FXC, Rust 1.100.0 x86_64-pc-windows-msvc, native GPUI 0.2.2 and
gpui-component 0.5.1. Only a feature on the locked Windows binding changed.
Cargo repeated the existing proc-macro-error2 future-incompatibility warning.

| Check | Result | Evidence |
| --- | --- | --- |
| Formatting, locked workspace check and all-target Clippy with warnings denied | PASS | All exit 0 |
| Locked workspace tests | PASS | 19 passed, 9 opt-in cases ignored by default |
| All operation tests including opt-in cases | PASS | 14 passed, including the nine default operation tests |
| Locked Debug and Release builds | PASS | Both exit 0 |
| Locked Release Cargo run | PASS | Native 125% window, copy, cooperative close and normal exit |
| Hosted Windows | PASS | [Baseline](https://github.com/ananwanan/AnovaFiles/actions/runs/48928519602), [transfer revision](https://github.com/ananwanan/AnovaFiles/actions/runs/48936160843), [dialog and queue revision](https://github.com/ananwanan/AnovaFiles/actions/runs/48936869751) |

Reproduce the seven build and launch commands in [README](../../README.md).
For the opt-in cases use a desktop session with a fixed local temporary
volume, symlink permission and a writable scratch directory on another
physical drive. The suite creates its own temporary children. The recycle
test leaves a disposable item in the Recycle Bin.

```powershell
$env:ANOVA_SECOND_VOLUME = (Resolve-Path .\target).Path
cargo test -p anova-fs --locked --test operations -- --include-ignored --nocapture
cargo test -p anova-fs --release --locked --test operations queue_memory_and_navigation -- --ignored --nocapture
```

The local tests used C: temporary folders and D: temporary destinations.
They verified no-clobber creation, invalid and reserved names, empty and
Unicode items, long paths, case-only and regular renames, recursive content
integrity, multi-selection, same-volume moves and a real cross-volume tree
move. They covered source loss, partial cut retention, skip, cancel,
replacement, keep both, late external mutation, directory merges, mixed
types, a descendant destination, link and junction refusal, ACL denial,
exclusive sharing, read-only refusal, permanent removal, Shell recycling,
event closure and a queue full of accepted tasks. A separate Shell namespace
check found the disposable recycle fixture by name.

Initial failures exposed Windows allowing removal of a read-only file and
link refusal after destination creation. Explicit writable checks and tree
preflight fixed both. A later merge test verified preservation of the entire
source tree when a child conflict prevents completion.

## Native Release interaction

Real Windows input injection, window captures and filesystem assertions were
used. The original 125% scale was restored and verified at the next launch.
Each scale ran the same test in a separate disposable directory.

| Windows scale | GPUI scale | Result | Example capture |
| --- | --- | --- | --- |
| 100% | 1.0 | PASS | [New item](../validation/m2/100-new.png) |
| 125% | 1.25 | PASS | [Context menu](../validation/m2/125-menu.png) |
| 150% | 1.5 | PASS | [Permanent confirmation](../validation/m2/150-confirmed.png) |
| 200% | 2.0 | PASS | [Conflict](../validation/m2/200-conflict.png) |

1. Navigate to an empty temporary directory. Create a file, verify its selection,
   rename with F2 and copy and paste in place. Choose Keep both.
2. Cancel Shift+Delete, verify the source, repeat and confirm. Verify only
   the selected path disappeared and the second file survived.
3. Switch to the light theme. Right-click the remaining file and dismiss
   the menu. Press Delete and verify the recycle prompt, then cancel.
   The first run exposed Escape clearing selection. Scoping the dismissal
   action to the modal fixed this on the four-scale rerun.

Additional 125% checks covered toolbar folder creation, right-click preserving
multiple selections, applying Keep both across a file and folder, cut/paste
into a child, actual recycling and automatic refresh. Enter invoked Windows
application selection for a disposable text file. Choosing Notepad once
opened it. Double-click opened the same document in Notepad.

## Progress, cancellation and lifecycle

- **PASS.** During a 12 GiB copy a staging file was present before and after
  navigating away. Alt+Up to the parent took 17.24 ms and Down to a visible
  highlight took 19.86 ms in one trial. The [running panel](../validation/m2/running.png)
  showed 17% and byte counts. The first close cancelled the transfer, the
  source remained and the destination was empty. The second close exited.
- **PASS.** The 2 GiB cancellation test requested cancellation at 358,612,992
  bytes after two byte updates. Receipt of the terminal result took 23.93 ms.
  Blocking OS calls can delay observation of the token.
- **PASS.** A Release process held one conflict and a 100,000-entry synthetic
  selection. Sampled working sets before filling the queue, after eight
  shared snapshots, and after 10,000 rejected submissions were 37,756,928,
  37,756,928 and 37,773,312 bytes. Private bytes stayed at 31,248,384.
  Sample the process at each printed checkpoint with Get-Process. The
  independent browser finished opening a different directory while the
  conflict waited. The original job then completed in its original folder.
  All eight queued cancellations produced ordered terminal results.

## Performance

Intel Core i5-12600KF, RTX 4060 Ti, KIOXIA EXCERIA G2 SSD on D:. Each fixture
had the indicated count of zero-byte regular files plus an empty Child folder.
Both Release binaries used the same directories, 125% scaling and test
harness. The M1 control was built from the specified main archive using its
lockfile. M1 ran first at each size, so filesystem caching can favor M2.

Each cell shows **M1 → M2**, in milliseconds except memory. Each latency pair
is median / p95. [Raw samples](../validation/m2/timings.json) include capture
timestamps in 100 ns ticks and working sets in bytes.

| Files | First visible row | Down to highlight | Frame interval | Peak MiB |
| ---: | --- | --- | --- | --- |
| 1,000 | 27.90 / 44.55 → 27.65 / 31.89 | 15.34 / 27.87 → 16.36 / 17.84 | 16.67 / 16.67 → 16.67 / 16.67 | 75.2 → 74.5 |
| 10,000 | 32.13 / 58.37 → 27.49 / 28.30 | 16.20 / 21.82 → 16.63 / 23.43 | 16.67 / 16.67 → 16.67 / 16.67 | 78.4 → 76.4 |
| 100,000 | 32.34 / 53.33 → 29.98 / 37.20 | 15.84 / 18.14 → 15.75 / 18.64 | 16.67 / 16.67 → 16.67 / 16.67 | 110.5 → 111.6 |
| 1,000,000 | 32.88 / 62.17 → 27.48 / 30.02 | 16.23 / 22.77 → 15.64 / 17.00 | 16.67 / 16.67 → 16.67 / 16.67 | 515.2 → 515.2 |

For each size, start in Child, time five Alt+Up operations to the first row
border and return between attempts. Wait for the complete list before timing
twenty Down-key highlights, clearing selection between samples. Capture
four seconds of wheel scrolling with Windows.Graphics.Capture. Frame
intervals measure delivered frames. M2 captured 238, 239, 238 and 238 frames.
The longest interval was 22.22 ms. The million-file run included three
Ctrl+A trials of 173.50, 160.55 and 160.49 ms. Bulk selection still costs
synchronous time even though submitting a snapshot is cheap.

The earlier M2 pass measured Down p95 of 29.28, 28.88, 27.57 and 22.46 ms.
The [historical M1 measurements](M1-REPORT.md#performance-evidence) used a
different drive and time. The closer paired rerun did not reproduce a
consistent large latency regression. The 10,000-entry p95 was 1.61 ms higher
and the largest working-set increase was 1.1 MiB. These short trials do not
establish a general speedup.

| Files | First worker batch | Last batch | Sorted completion | Peak MiB |
| ---: | ---: | ---: | ---: | ---: |
| 1,000 | 22.14 ms | 41.22 ms | 41.44 ms | 10.9 |
| 10,000 | 34.72 ms | 465.69 ms | 467.95 ms | 14.6 |
| 100,000 | 29.62 ms | 3.82 s | 3.84 s | 46.9 |
| 1,000,000 | 19.91 ms | 33.58 s | 33.86 s | 409.8 |

Set ANOVA_STRESS_FIXTURE to the disposable fixture root and
ANOVA_STRESS_ENTRIES to the file count. Run
`cargo test -p anova-fs --release --locked --test local paired_directory_stress -- --ignored --nocapture`.
Peak working set was sampled at 5 ms intervals. The initial C: temporary
directory trial gave 62.11 ms, 535.34 ms and 10.12 s through 100,000 entries.
The first million-file run was interrupted for the VS reinstall and excluded.
The 10.12 s result was dominated by batch delivery (10.10 s). Reusing the D:
fixtures brought the same worker to 3.84 s at that size versus historical M1
3.65 s. Storage and concurrent load varied. Their independent contributions
remain uncertain.

## Boundaries and residual risks

- Results are per task. Errors and prior effects can coexist. Cancellation
  during source removal can leave both destination copies and some sources.
  A failed cleanup is reported. There is no rollback or crash journal.
- Content staging checks file identity, length and timestamps. It does not
  hash data or preserve the complete NTFS metadata model, including alternate
  streams, custom ACLs, EFS and hard-link relationships. Use ordinary data files.
- Preflight retains a tree in memory and rejects depth over 256. Rechecks
  cannot eliminate all concurrent path swaps. The user must still trust
  applications that can mutate the same directories.
- Recycle refuses unsupported Shell paths, including paths outside fixed
  local drives and over the Shell length limit. There is no permanent fallback.
- **NOT RUN** for deliberate disk exhaustion, network-share interruption and
  power loss. These fault injections need an isolated capacity-limited volume,
  disposable share or VM. No production drive was filled or disconnected.
  Other operating systems and physical input devices were outside this run.
