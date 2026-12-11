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
M0 remained separate from main at branch creation. The [baseline push
workflow](https://github.com/ananwanan/AnovaFiles/actions/runs/48597845906)
passed on that exact revision. Toolchain and CI setup are inherited.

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
| Windows hosted CI | NOT RUN | Awaiting results from the M1 push |

The default test suite covers true empty and nested temp directories, Chinese
and Japanese names, emoji, spaces, paths longer than 260 characters, sizes
and dates, hidden attributes, Junctions, ACL denial, missing directories,
metadata races, selection, history, refresh, stale events and worker closure
under backpressure.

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

## Performance procedure

Real filesystem tests create files in a temporary directory and time the
worker from submission to the first and last batches and the sorted result.
Synthetic tests time only the in-memory projection. Run at 1,000, 10,000,
100,000 and 1,000,000 entries by setting `ANOVA_STRESS_ENTRIES` and selecting
the respective ignored test:

```powershell
cargo test -p anova-fs --release --locked --test local real_directory_stress -- --ignored --nocapture
cargo test -p anova-core --release --locked synthetic_projection_stress -- --ignored --nocapture
```

Sample the test process's peak working set independently from the GUI.
Use a Windows presentation trace and input-to-visible measurements for GUI
timing. Headless worker timing does not establish presentation timing.

## Known limits

The browser displays a directory snapshot until F5 refreshes it. Sorting a
large snapshot and waiting for blocking Windows calls can delay a replacement
request. The worker retains a full catalog and sorted projection in memory.
The selection model keeps explicit membership, so selecting or reconciling a
very large selection has synchronous cost. Aliases keep their lexical
identity. File launching and all file-write controls are outside M1.

## M2 gate

**BLOCKED** pending hosted CI, remaining DPI observations and full performance
evidence.
