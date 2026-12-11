# M1 implementation and validation report

## Implementation

M1 delivers read-only local browsing in the native GPUI shell.

| Location | Changes |
| --- | --- |
| `crates/anova-core/src/` | Native path and entry model, history, selection, sort/filter projection, typed errors and generation IDs |
| `crates/anova-fs/` | Standard filesystem iteration, target-gated Windows known folders and drive discovery, bounded worker, filesystem tests |
| `crates/anova-ui/src/` | Split shell, listing and navigation state, local controls and status, unchanged virtualized list mechanism |
| `Cargo.toml`, `Cargo.lock` | Workspace and direct dependencies on existing locked versions |
| `README.md`, `docs/` | Usage, architecture, roadmap and acceptance |

The branch starts at M0 revision
`61f81632dae9c74ecdd20cc3b6fff42b50a6ffa56197504ad1b4fd2436c04e82`.
The [baseline push workflow](https://github.com/ananwanan/AnovaFiles/actions/runs/48597845906)
passed on that exact revision. The fetched main already contained M0 through
[PR #1](https://github.com/ananwanan/AnovaFiles/pull/1). The M1 branch started
from the specified M0 commit. Toolchain and CI setup are inherited.

## Local Windows validation

Windows 11 x64, Rust 1.100.0 MSVC, GPUI 0.2.2 and GPUI Component 0.5.1.
Local builds set `GPUI_FXC_PATH` to the installed 10.0.26100.0 SDK x64 FXC.
Cargo reported the inherited `proc-macro-error2` future-incompatibility advisory.

| Check | Result | Evidence |
| --- | --- | --- |
| `cargo fmt --all -- --check` | PASS | Exit 0 |
| `cargo check --workspace --locked` | PASS | All four crates checked |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | PASS | Exit 0 |
| `cargo test --workspace --locked` | PASS | 10 passed, 3 opt-in tests ignored by default |
| `cargo build --workspace --locked` | PASS | Native debug executable |
| `cargo build --workspace --release --locked` | PASS | Native Release executable |
| `cargo run -p anova-app --release --locked` | PASS | Native window opened and closed at 125% |
| Opt-in Windows symlink case | PASS | Directory link and dangling file link distinguished |
| Windows hosted CI | PASS | The [Windows workflow](https://github.com/ananwanan/AnovaFiles/actions/runs/48795599651) passed all six locked validation steps on implementation revision `757432ebf5e75e169265cc91a843f07f8033c773129f75f9dddc16f867fe8b40` |

The default test suite covers true empty and nested temp directories, Chinese
and Japanese names, emoji, spaces, paths longer than 260 characters, sizes
and dates, hidden attributes, Junctions, ACL denial, missing directories,
metadata races, selection, history, refresh, stale events and worker closure
under backpressure.

## Native GUI validation

The Release build ran on Windows 11 Pro build 26300 with an RTX 4060 Ti and a
2560 × 1440 primary display configured at 179 Hz. Native input automation and window captures
verified the disposable fixture. The original 125% Windows scale was restored.

| Windows scale | GPUI scale | Result | Observed behavior |
| --- | --- | --- | --- |
| 100% | 1.0 | PASS | Unicode rows, aligned columns and status, range selection, refresh, history, invalid path, filter, hidden files, sorting, theme and child navigation |
| 125% | 1.25 | PASS | Same checks, plus the locked Cargo run and the separate GUI performance measurements |
| 150% | 1.5 | PASS | Same fixture interaction in both themes with readable focus and columns |
| 200% | 2.0 | PASS | The final default window kept the status above the taskbar, Ctrl+click selected disjoint rows, invalid address preserved the listing, and all columns remained visible |

All four test windows closed and the process logged normal exit. The first
200% run exposed taskbar overlap. The final build reserves more vertical
space for the taskbar and caption and was retested at all four scales.

## Manual GUI smoke test

At each Windows display scale of 100%, 125%, 150% and 200%, launch
`cargo run -p anova-app --release --locked`. Check the startup scale log and
the rendered window. Use a disposable folder with a child directory, two
visible files and a file marked with the Windows Hidden attribute.

1. Open the folder with Ctrl+L, paste its path, and press Enter. Check the
   sidebar, columns, filename text, status totals and focus outline.
2. Use Shift selection and Ctrl+A. Press F5 and verify the selection survived.
   Clear it with Esc, and open the child with Enter or double-click.
3. Use Alt+Left, Alt+Right and Alt+Up, then enter a missing directory. Check
   that the error appears and the previous listing remains.
4. Filter to one file, clear the filter, toggle hidden files, sort by size
   and switch themes. Close the window and confirm the process exits.

## Scroll and mouse navigation follow-up

| Check | Result | Evidence |
| --- | --- | --- |
| Locked local checks | PASS | Formatting, check, Clippy, 10 default tests, debug and Release builds |
| Release scroll and mouse navigation | PASS | Checked at 100%, 125%, 150% and 200% DPI with a disposable directory containing 1,000 files and one child folder |
| Physical mouse hardware | NOT RUN | Used injected Windows wheel and XButton input in the native Release window |

The file scrollbar stayed visible on the overflowing list. One wheel notch
moved three rows with the machine's system setting. Dragging the thumb moved
the viewport near the end of the listing, and the empty child did not show a
file scrollbar. Windows XButton1 and XButton2 traversed the existing Back and
Forward history. The original 125% scale was restored.

## Performance evidence

Headless tests ran in Release on an Intel Core i5-12600KF with a Kingston
SNV2S1000G NVMe SSD and NTFS, with 32 GiB installed RAM. Each real directory contained zero-byte files
created by the test in the system temporary directory. Timing began at worker
submission after fixture creation. The last batch marks delivery of all
entries and the final result includes sorting and building the row index.
The real test process peak working set was sampled every 100 ms. Each row is
one run on this machine.

| Real files | Result | First batch | Last batch | Sorted completion | Peak working set |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1,000 | PASS | 25.98 ms | 45.24 ms | 45.46 ms | 11.1 MiB |
| 10,000 | PASS | 19.83 ms | 351.20 ms | 353.19 ms | 14.8 MiB |
| 100,000 | PASS | 21.31 ms | 3.62 s | 3.65 s | 47.0 MiB |
| 1,000,000 | PASS | 25.08 ms | 43.97 s | 44.27 s | 378.9 MiB |

The synthetic benchmark times projection from a prebuilt reverse-order
fixture with Unicode names. Each process peak covers fixture allocation and
projection and was sampled every 2 ms.

| Synthetic entries | Result | Sorted projection | Peak working set |
| ---: | --- | ---: | ---: |
| 1,000 | PASS | 0.52 ms | 5.7 MiB |
| 10,000 | PASS | 4.62 ms | 9.1 MiB |
| 100,000 | PASS | 37.93 ms | 39.7 MiB |
| 1,000,000 | PASS | 507.41 ms | 356.5 MiB |

To reproduce the headless measurements, set `ANOVA_STRESS_ENTRIES` to each
desired count and run the corresponding ignored test.

```powershell
cargo test -p anova-fs --release --locked --test local real_directory_stress -- --ignored --nocapture
cargo test -p anova-core --release --locked synthetic_projection_stress -- --ignored --nocapture
```

At 125% scale the native Release GUI was timed with actual Windows inputs and
screen pixel probes. Alt+Up navigated from an empty child into the measured
directory, and the first visible row border ended the timer. The Down key on
the loaded listing was timed to its visible selection highlight. Window
capture timestamps from `Windows.Graphics.Capture` measure intervals between
delivered frames during scrolling. These intervals describe visible update
cadence. The additional DXGI ETW swap-chain trace was **BLOCKED** by Windows
error `Access is denied` when starting the provider as a standard user. It
can be reproduced from an elevated terminal with
`logman start AnovaM1Dxgi -p Microsoft-Windows-DXGI 0xFFFFFFFFFFFFFFFF 5 -o anova-dxgi.etl -ets`,
followed by `logman stop AnovaM1Dxgi -ets` after scrolling.

The GUI fixtures each held the specified number of files and one empty child
folder. Each row summarizes five first-row trials, twenty Down-key trials and
one four-second wheel-scroll capture. The Windows process high-water working
set covers the entire scenario. Frame intervals use the capture timestamps.
All times are from this machine.

| Files | Result | First visible p50 / p95 | Down to highlight p50 / p95 | Frame interval p50 / p95 | Max frame interval | Captured frames | Peak working set |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | PASS | 33.13 / 45.78 ms | 16.71 / 23.14 ms | 16.67 / 16.67 ms | 22.22 ms | 238 | 71.3 MiB |
| 10,000 | PASS | 33.76 / 51.74 ms | 16.44 / 25.51 ms | 16.67 / 16.67 ms | 22.22 ms | 239 | 76.3 MiB |
| 100,000 | PASS | 50.97 / 57.45 ms | 16.45 / 17.56 ms | 16.67 / 16.67 ms | 22.22 ms | 238 | 116.8 MiB |
| 1,000,000 | PASS | 141.49 / 314.14 ms | 16.90 / 24.01 ms | 16.67 / 22.22 ms | 22.22 ms | 231 | 559.2 MiB |

The million-file window showed 1,000,001 items, including the child folder,
before the input and scrolling measurements. Ctrl+A on that loaded listing
took 273.76, 283.83 and 297.84 ms to display the selection in three trials.
The 559.2 MiB GUI peak includes that scenario. An independent ten-trial
10,000-file run measured 43.11 ms median and 55.58 ms p95 to the first visible
row.

## Known limits

The browser displays a directory snapshot until F5 refreshes it. Filter and
sort edits made during initial enumeration take effect on the completed
snapshot. Sorting a
large snapshot and waiting for blocking Windows calls can delay a replacement
request. The worker retains a full catalog and sorted projection in memory.
The selection model keeps explicit membership, so selecting or reconciling a
very large selection has synchronous cost. Aliases keep their lexical
identity. File launching and all file-write controls are outside M1.

For tighter large-directory budgets, prioritize peak catalog and index
memory, cancellation during sorting, and the cost of bulk selection. Carry
forward the typed error and cancellation contracts when adding file tasks.

## M2 gate

**PASS.** Required Windows builds, headless tests, hosted CI, four-scale
interaction and measured stress checks passed. M1 is eligible to enter M2.
The measured large-directory costs remain performance follow-up items.
