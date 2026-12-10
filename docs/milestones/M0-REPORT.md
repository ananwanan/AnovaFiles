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

The GPUI window probe, workspace dependency resolution, formatting and the locked type check passed locally. Full-shell smoke tests, release validation and remote CI are required before M0 acceptance.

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

Close all mandatory M0 gates before M1. Then implement real Windows local
enumeration with native identifiers, bounded batches and cooperative
cancellation. Reject stale generations, preserve selection by stable identity
and test Unicode, inaccessible directories and reparse points with temporary
fixtures. Keep file mutations, tab lifecycle and remote providers in their
scheduled milestones.
