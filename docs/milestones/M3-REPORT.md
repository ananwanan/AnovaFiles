# M3 Windows validation report

See the [plan](M3.md), [architecture](../ARCHITECTURE.md#m3-workspace-and-lifecycle)
and [keyboard guide](../../README.md#tabs-and-split-view). Local functional
checks passed. The hosted gate requires green Windows checks on the
[current PR head](https://github.com/ananwanan/AnovaFiles/pulls?q=head%3Afeat%2Fm3).
Performance budgets remain stretch goals.

## Environment and checks

Windows 11 Pro 26300, i5-12600KF, RTX 4060 Ti, D: SSD fixtures,
VS 2026, Rust 1.100.0 x64 MSVC, pinned GPUI 0.2.2 and Component 0.5.1.
Use the [README commands](../../README.md#build-run-and-test). The two serde
crates and tempfile were already locked. Cargo still reports the upstream
proc-macro-error2 future compatibility warning.

| Check | Result | Evidence |
| --- | --- | --- |
| Format, locked workspace check, all-target Clippy with warnings denied | PASS | Exit 0 |
| Locked workspace tests | PASS | 27 passed, 9 opt-in cases ignored by default |
| M2 operations plus M3 transfer cases, including ignored | PASS | 16 passed, including real cross-volume move, recycling, links, junctions, sharing and ACL failures |
| Directory symlink opt-in | PASS | Directory and dangling links |
| Locked Debug and Release builds | PASS | Both exit 0 |
| Locked Release Cargo run | PASS | Scale 1.25, transfer, cooperative shutdown, exit 0 |
| Hosted checks | Required | [Earlier functional push](https://github.com/ananwanan/AnovaFiles/actions/runs/48973925332). Use final PR checks for acceptance. |

The final local rerun at 370937e includes grouped exports and the test
dependency declaration. M3.7 added focus restoration and headless tests
after the editor retention trial. The operation suite used a temporary C:
source and an isolated D: destination. It leaves a test item in the Recycle
Bin. Run these commands with symlink permission and writable scratch space.

```powershell
$env:ANOVA_SECOND_VOLUME = (Resolve-Path .\target).Path
cargo test -p anova-fs --locked --test operations -- --include-ignored --nocapture
cargo test -p anova-fs --locked --test local directory_and_dangling_file_symlinks -- --ignored
cargo test -p anova-fs --release --locked --test local two_bounded -- --nocapture
```

## Native interaction and recovery

Real Windows keyboard and pointer injection, screen capture, session inspection
and filesystem assertions used disposable directories and a process-local
LOCALAPPDATA override. Each launch reported the requested scale. Restored
125% and verified it on the Cargo launch.

| Scale | Result | Example |
| --- | --- | --- |
| 100% | PASS | [Two folders](../validation/m3/100-pair.png) |
| 125% | PASS | [Light theme and filter](../validation/m3/125-light.png) |
| 150% | PASS | [Resized split](../validation/m3/150-pair.png) |
| 200% | PASS | [Conflict after switching](../validation/m3/200-conflict.png) |

1. Start with two files in Source and an empty Target. Open a second tab,
   switch back and split. Set the right address and use Ctrl+F6 to return.
   Copy the first file and move the second. Check content and absence at
   the move source. Drag the divider from 0.5 to about 0.548.
2. Click a right row. Toggle the theme, cycle tabs, close and reopen,
   switch back and filter the right list. Restart and switch sides. Verify
   both paths, active tab, order, filter, ratio and theme.
3. Copy the first file again. Switch tabs while the conflict is open.
   Cancel and check existing content. A separate headless test closes the
   origin before replying Keep both and checks both file contents.

At 125%, right-click Duplicate and Left, middle close, reopen and 16 rapid switches against the million-entry directory passed.
The M2 GUI sequence passed for new, rename, paste with Keep both, permanent
cancel and confirmation, right-click and recycle cancellation. A missing
saved folder recovered via Ctrl+L. Malformed and future-version files
retained their hashes after navigation. Tests also covered Unicode, an
unpaired UTF-16 surrogate, an ignored partial stage and invalid indexes.

A [4 GiB copy](../validation/m3/copying.png) was staging before navigation,
after Alt+Up and after Ctrl+W. Both final lengths were 4 GiB in the original
folders. A second copy was cancelled by the first window close, leaving the
destination empty and window alive. The next close exited normally.
The 2 GiB operation test requested cancellation at 321,912,832 bytes and
received the terminal result after 30.30 ms. The two-lane test took 1.52 ms
from the end of 1,000 replacements to a final empty listing. This includes
delivery and polling. Neither sample bounds blocking OS calls.

### Last-tab close follow-up

**PASS** on Windows Release at 125%. Clicking the final tab close button,
middle-clicking the tab and pressing Ctrl+W each exited with code zero and
preserved the session. Ctrl+W with two tabs kept the window open. During
a 4 GiB copy the first final-tab close cancelled the transfer, kept the
source intact and left the target empty. A second click exited. Format,
locked check, Clippy, workspace tests and both builds passed again.

## Resource trials

Two browser threads per window, one pending request and four output slots
per lane. The integration test checked both capacities, stale generations,
closed IDs, independent delivery and channel closure. Process thread counts
include GPUI and platform threads.

In Release at 125%, start in an empty Child folder. Create and close 99 tabs
ten times, then ten more, checking persisted counts at both ends of each group.
This exercised [100 simultaneous tabs](../validation/m3/hundred.png) and
1,000 creation/closure cycles. Sample Get-Process after each group.

| Trial | Start private MiB | End private MiB | Start / end working set MiB |
| --- | ---: | ---: | ---: |
| [Before editor reuse](../validation/m3/cycles.jsonl) | 132.9 | 156.0 | 112.4 / 135.8 |
| [After editor reuse](../validation/m3/pooled.jsonl) | 133.1 | 134.7 | 112.0 / 114.0 |

The first trial showed continued growth. Component input context menus
retain their editors. Reusing editor entities with new state and scoped
subscriptions flattened growth in the rerun. Input cadence and concurrent
work differed. The rerun counted 49 process threads initially and 48 after
the cycles. Open the million-file folder in a second tab and split it.
After four seconds of [simultaneous loading](../validation/m3/dualstress.png),
working set was 176.9 MiB. Three seconds after closing the loading tab it
was 119.2 MiB. Reopen and switch away to exercise eviction again.
The test did not hold two complete million-entry projections.

## Comparable performance

The [raw observations](../validation/m3/timings.json) compare a ccd7258
archive with a distinct Cargo binary name and M3 a68757a before editor reuse.
Both used Release, 125% and the same D: fixtures. M3 ran first. The control
build shared the build cache, so local workspace release artifacts were
cleaned and rebuilt after a stale M2 core caused an import failure.
Each folder had N zero-byte files and one empty Child. Follow the
[M2 method](M2-REPORT.md#performance). Time five Alt+Up transitions from
Child to the first border. After settling, measure twenty Down highlights
with Escape between samples and four seconds of wheel scrolling using
Windows.Graphics.Capture. Frame timestamps use 100 ns ticks.
Pairs are median / inclusive p95 ms. Memory is peak working set and
end-of-capture private bytes in MiB. Values read M2 → M3.

| N | First visible | Down highlight | Peak working set | Private |
| ---: | --- | --- | --- | --- |
| 1,000 | 29.24 / 42.83 → 32.44 / 41.56 | 18.18 / 29.33 → 20.58 / 27.22 | 122.2 → 122.5 | 131.7 → 132.6 |
| 10,000 | 28.43 / 33.95 → 34.71 / 39.58 | 18.59 / 25.44 → 17.96 / 28.21 | 123.1 → 123.0 | 137.5 → 138.0 |
| 100,000 | 29.01 / 38.88 → 36.42 / 45.44 | 16.36 / 23.37 → 18.64 / 23.20 | 154.5 → 155.9 | 170.0 → 168.6 |
| 1,000,000 | 32.79 / 40.80 → 40.24 / 43.37 | 16.72 / 29.17 → 17.01 / 26.15 | 566.7 → 568.7 | 496.9 → 496.0 |

All eight frame trials yielded 16.67 / 22.22 ms. M3 delivered 225, 223,
228 and 217 frames. M3 million-item Ctrl+A took 230.97, 233.28 and
238.71 ms. The historical 16.67 ms p95 did not reproduce on either build.
First-row medians increased 3.20–7.45 ms. These short sequential trials
cannot separate caching, concurrent load and code cost. Performance parity
is unverified. The 16.67 ms frame target was missed at p95.

Set ANOVA_STRESS_FIXTURE to each directory and ANOVA_STRESS_ENTRIES to N.
Run `cargo test -p anova-fs --release --locked --test local paired_directory_stress -- --ignored --nocapture`.
The worker trial overlapped other validation.

| N | First batch | Last batch | Sorted |
| ---: | ---: | ---: | ---: |
| 1,000 | 14.40 ms | 36.49 ms | 36.73 ms |
| 10,000 | 16.30 ms | 366.17 ms | 369.46 ms |
| 100,000 | 23.15 ms | 4.32 s | 4.35 s |
| 1,000,000 | 25.92 ms | 41.19 s | 41.59 s |

## Remaining limits

- **FAIL** against the stretch frame p95 target. No unresolved local
  functional failure was observed. **BLOCKED** checks at report time were absent.
- **NOT RUN** for hard power loss, disk exhaustion, unavailable network
  shares and physical keyboard or mouse devices. Use a disposable VM,
  quota-limited volume and test share for destructive fault injection.
- Full visible snapshots and bulk selection still scale with folder size.
  Suspension can drop large selections. See the [retention policy](../ARCHITECTURE.md#m3-workspace-and-lifecycle).
  The [M2 mutation limitations](M2-REPORT.md#boundaries-and-residual-risks)
  still apply. No durability or metadata guarantees were added to transfers.
