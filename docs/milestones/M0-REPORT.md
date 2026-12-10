# M0 implementation and validation report

## Implementation

AnovaFiles opens a native GPUI window with Windows decorations and a preferred
client size of 1200 × 800 logical pixels. The initial size adapts to the primary
display and the window requests a 780 × 480 logical pixel minimum. The Home tab
holds a deterministic fixture browser with address editing, typed location
errors, history, search, a details list, keyboard selection and status. Tab
lifecycle, layout changes, file mutations, devices and network controls are
visibly disabled. The Home view aggregates the four demo locations.

## Architecture and dependencies

- `anova-app` composes the application and reports startup, window creation
  errors and shutdown through tracing. It uses the Windows event loop and
  native title bar.
- `anova-core` holds stable fixture IDs, navigation and selection state,
  commands, events and typed domain errors. Demo addresses resolve to a closed
  set of location IDs. M1 local identifiers should store native paths in
  `PathBuf` or `OsString` independently of display text.
- `anova-ui` renders the range requested by GPUI's `uniform_list` and uses
  semantic tokens for color, spacing and sizing. The editable fields use GPUI
  Component's input state and root. The filter runs over 12 fixed entries.
  Refresh counts the matching fixture entries on GPUI's background executor.
  A single owned task suppresses overlapping refreshes and drops with the view.
  Completion updates the UI only when its captured generation still matches.
  There is no application-level filesystem or network work during rendering.
- The lockfile selects crates.io GPUI **0.2.2** and GPUI Component **0.5.1**,
  both Apache-2.0. The component manifest accepts GPUI 0.2.2 and both use
  edition 2024. The selected GPUI package records source revision
  `69e2130295c2649963eb639fc70b4f2ee8ea1624` with a dirty packaging flag.
  GPUI Component records `0f0ab35233212f8f3277028995caf0c41e13ee6c`.
  The lockfile's registry checksums identify the actual published packages.
  GPUI Component supplies maintained text editing, selection and IME handling.
  Its optional WebView feature is disabled. GPUI builds its native Windows
  resource and Direct3D shaders using the Windows SDK.
- The implementation is pinned to Rust **1.100.0** for the MSVC x64 host.
  These upstream packages omit a declared Rust minimum. The validation is for
  the pinned toolchain. Cargo emits a future-incompatibility warning for
  transitive `proc-macro-error2 2.0.1` (private `proc_macro` re-export).
  The diagnostic can be inspected with `cargo report future-incompatibilities`.

## Changed files

| Path | Changes |
| --- | --- |
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.gitignore` | Workspace, dependency and toolchain pins, build output ignore |
| `crates/anova-app/` | Native startup, window options, diagnostics and exit status |
| `crates/anova-core/` | Demo model and headless tests |
| `crates/anova-ui/` | Shell, keyboard actions, refresh and theme tokens |
| `assets/README.md` | System glyph provenance |
| `.github/workflows/windows.yml` | Read-only Windows x64 CI with debug and release builds |
| `README.md`, `docs/ROADMAP.md`, `docs/milestones/M0.md`, this report | Prerequisites, scope and acceptance evidence |

## Validation environment

Windows 11 Pro x64 build 26300, Visual Studio 2026 Enterprise with MSVC
14.52.37025, Windows SDK 10.0.26100.0 and 10.0.28000.0 installed, Rust
1.100.0 (host `x86_64-pc-windows-msvc`). The system enumerated an NVIDIA
GeForce RTX 4060 Ti and an Oray indirect display adapter.

Before building the shell, a minimal GPUI 0.2.2 probe compiled and linked with
MSVC, showed a native window and rendered text. Closing the native caption
button removed the window and ended the process.

## Acceptance results

### Local Windows commands

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo fmt --all -- --check` | PASS | Exit 0 |
| `cargo check --workspace --locked` | PASS | All three crates checked |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | PASS | Exit 0 |
| `cargo test --workspace --locked` | PASS | 6 passed, 0 failed, 0 ignored. All tests are in `anova-core`. |
| `cargo build --workspace --locked` | PASS | MSVC Debug executable linked |
| `cargo build --workspace --release --locked` | PASS | MSVC Release executable linked with SDK 10.0.26100.0 FXC |
| `cargo run -p anova-app --locked` | PASS | Debug launched, rendered and exited with code 0 |
| `cargo run -p anova-app --release --locked` | PASS | Release launched, accepted input and exited with code 0 |

### Milestone gates

| Acceptance criterion | Result | Evidence |
| --- | --- | --- |
| Workspace and pinned dependencies | PASS | Rust edition 2024, three crates, repository toolchain pin and checked-in lockfile. Locked local and hosted resolution succeeded. |
| Native Windows compile and real desktop launch | PASS | Debug and Release rendered on interactive Windows 11 x64. |
| Shell rendering and interaction | PASS | Home showed 12 entries and all four columns. Sidebar, Back, Forward, Parent, editable address, invalid-address error, live filter, empty result, disabled Delete and asynchronous refresh were exercised. |
| Light and dark themes | PASS | Switched in both directions via the toolbar and keyboard. |
| Demo selection and keyboard focus | PASS | Click and arrow selection updated the highlight and status count. Escape cleared selection. Ctrl+L, Ctrl+F and Tab moved focus with a visible outline. |
| Window lifecycle and minimum | PASS | Release was resized using the native Size menu. Shrinking stopped at the configured client minimum. The four columns, toolbar and status stayed visible and the list scrolled. Maximize, restore, minimize and close were observed. |
| DPI scaling | PASS | Four Windows scale settings confirmed by GPUI startup logs and on-screen checks below. |
| Core tests, formatting and Clippy | PASS | All required local commands exited successfully. |
| Debug and Release builds | PASS | Both linked and ran on Windows x64. |
| Windows CI | PASS | The [Windows validation job](https://github.com/ananwanan/AnovaFiles/actions/runs/48595340421) passed all six commands for implementation revision `3429f74`. |
| Documentation and M0 scope | PASS | Setup, commands, GUI reproduction, scope and limitations are documented. File operations and tab lifecycle remain disabled. |
| All mandatory acceptance gates verified | PASS | Local builds, interactive Windows checks and hosted validation passed. |

### DPI observations

Displayed on the primary 2560 × 1440 monitor. Windows was restored to its
original 125% scale after the tests.

| Windows scale | GPUI scale | Result | Evidence |
| --- | --- | --- | --- |
| 100% | 1.0 | PASS | Debug rendered the caption, toolbar, aligned columns, file entries and status. Address focus and validation were visible. |
| 125% | 1.25 | PASS | Debug and Release rendered both themes. Release resized to the minimum, kept its columns and status visible, scrolled and restored correctly. |
| 150% | 1.5 | PASS | Debug rendered both themes with aligned columns, visible keyboard focus, selection and status. |
| 200% | 2.0 | PASS | Debug opened with a shorter client area. The last row was reachable by scrolling, and selection, theme toggle and status remained visible. |

### Resolved failures

- The first hosted run failed with `fatal: couldn't find remote ref` for a
  64-character commit ID. The repository uses SHA-256 object IDs. Checkout
  v6.0.3 initializes the correct object format.
- The second hosted run failed with `target tuple in channel name`. Rustup on
  the runner requires the toolchain file to contain the version without the
  host suffix. The workflow reads that version and explicitly installs the
  x64 MSVC toolchain.
- The initial local Release build failed with `Failed to find fxc.exe`.
  The SDK lives outside GPUI's default lookup path on this host. Setting
  `GPUI_FXC_PATH` to the installed SDK's x64 FXC resolved the build. CI discovers
  FXC under the registered SDK root.
- Running Cargo while a directly launched Debug executable was still open
  yielded Windows error 5 on replacement. Closing the running app allowed
  the locked command to build and run successfully.

### Known limitations

The fixture is local to the process and themes reset on relaunch. M0 targets
Windows x64. CI performs headless validation and desktop checks are run
interactively. Startup and idle benchmarks are **NOT RUN** because no isolated
measurement session or first-present trace was captured.

## Manual GUI smoke test

1. On an interactive Windows desktop, run
   `cargo run -p anova-app --release --locked`. Confirm the native caption,
   Home tab, editable fields, sidebar, all four columns, 12 demo items, zero
   selected and the version in the status bar.
2. Select a row by mouse. Press **F6**, then **↓** and **↑**, and verify the
   highlight and selected count. Press **Esc** and verify zero selected. Press
   **Tab** and **Shift+Tab** to check visible focus on the list and inputs.
3. Click **Downloads**, then exercise Back, Forward and Parent. Press
   **Ctrl+L**, type `demo:/Pictures` and press **Enter**. Confirm three items.
   Enter an unknown location and confirm a status error with the view intact.
4. Press **Ctrl+F** and type `coast`. Confirm one item. Type a query with no
   matches and confirm the empty state. Clear the query. Press **F5** and
   confirm the refreshed count. Verify disabled controls leave the demo intact.
5. Toggle both themes, resize down to the minimum, then maximize, restore,
   minimize and restore. Confirm the list scrolls and the caption, toolbar,
   headings and status remain usable. Close with the caption button and confirm
   the process exits.
6. In Windows **Settings → System → Display**, use 100%, 125%, 150% and 200%
   scale in turn. Relaunch the release app at each setting. Check the logged
   scale factor, clipping and focus, column alignment, selection, theme and
   caption controls. Record the display resolution and outcomes and restore the
   original display scale.

## Performance measurement

No performance figures are claimed. For a reproducible baseline, record the
Windows build, GPU/driver, display resolution and scale, binary revision and
foreground state. Measure from process start to first presented frame using
ETW, separating cold boots from repeated warm launches. After settling on the
same unfiltered Home view, sample private bytes and working set and calculate
CPU from the process CPU-time delta divided by elapsed wall time and logical
processor count. Report the idle interval, trial count and dispersion.

## M1 prerequisites

M0 passed its mandatory gates. Begin M1 with real Windows local
enumeration with native identifiers, bounded batches and cooperative
cancellation. Reject stale generations, preserve selection by stable identity
and test Unicode, inaccessible directories and reparse points with temporary
fixtures. Keep file mutations, tab lifecycle and remote providers in their
scheduled milestones.
