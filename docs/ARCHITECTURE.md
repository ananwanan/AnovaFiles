# Architecture and Product Design

## Product principles

Native GPU-rendered desktop UI; responsive interactions even under slow I/O; local-first data; familiar Explorer navigation with dual-pane and keyboard-first productivity; no web runtime. Windows first, then Linux and macOS after stable interfaces.

## Interface

Use a compact Zed-inspired design, dark and light themes, restrained borders and semantic design tokens. The shell consists of a title bar, tab strip, navigation controls (back, forward, up, refresh), editable breadcrumb/address field, search field, command toolbar, sidebar (Home, pinned folders, drives, network), central browser and status bar. Details view includes Name, Modified, Type, Size. Future layouts: icon grid with thumbnails, dual independent panes and optional preview panel. Support resize, DPI, keyboard focus, accessible names, meaningful empty/loading/error states and localized strings. Do not simulate real capabilities in production.

## Workspace boundaries

The executable opens the native window and composes the GPUI shell. The UI
depends on the core domain and the local worker, and the worker implements the
core filesystem interface. Core has no dependency on GPUI or Windows APIs.

## Local browsing

`Location` and `EntryId` store native paths. Entries retain native names and
optional size and modified timestamps. List indexes resolve a row in the
current projection. Selection, mouse events, and GPUI element IDs use the
underlying path. History commits after directory open succeeds, preserving the
previous listing on failure. Path identity is lexical and case-sensitive.

The Windows module supplies known folders, drive roots, and hidden and reparse
attributes. The adapter reads each directory entry without following the entry
for metadata. Opening a link to a directory requires explicit navigation.
Metadata races are reported as partial failures. Available size totals cover
visible regular files with size metadata.

A single worker owns blocking enumeration, filtering and sorting. Its mailbox
holds one pending request; replacement cancels active and queued work. Its
output holds four events, with up to 512 entries per batch. GPUI yields between
batches, rejects stale results by request ID, and renders only the visible
`uniform_list` range. Initial rows arrive in enumeration order; the completed
projection sorts folders first. The file scrollbar shares the virtual list's
scroll handle. Wheel line distances use the detail-row height, and mouse Back
and Forward buttons dispatch the existing history commands. A separate worker projection handles changes
to filters and sorting against the latest complete snapshot. Refresh keeps the
previous listing visible through the handoff and reconciles selection by path.

Cancellation is cooperative at iteration, projection and publication
boundaries. An OS call or the sort pass can finish before the worker observes
cancellation. Closing the window closes the output channel and releases a
producer waiting on backpressure without joining the thread on the UI.

## Task engine

Unify file operations, search, preview jobs, checksums and archive tasks using task IDs, progress snapshots, cancellation, conflict resolution and terminal results. States: Pending, Running, Paused (only where supported), Cancelling, Cancelled, Completed, Failed, with explicit partial outcomes. Avoid data loss: do not silently overwrite; stage custom copies where practical, verify relevant data before deleting the source on cross-volume moves, report partial effects, and use recycle/trash by default. Do not promise atomicity or undo for unsupported providers. Use a minimal shared task abstraction when M2 begins; expand in M5.

## Windows integration

Use windows-rs with target-specific modules. Candidate APIs: IFileOperation, IShellItem, IContextMenu, SHGetFileInfoW, IShellItemImageFactory, ReadDirectoryChangesW (or notify), ShellExecuteExW, SHGetKnownFolderPath, GetLogicalDriveStringsW, IDataObject and IDropTarget. Respect COM apartment initialization, shell threading requirements, message pumps, ownership and handle cleanup. Use a dedicated appropriate STA for shell operations when needed, not the GPUI render thread. Validate GPUI native HWND and OLE integration before enabling system menus and external drag/drop. Preserve UNC, long paths, junctions, Unicode, ACL failures, network disconnects and locked files.

## Technology candidates

- Rust edition 2024; GPUI with compatible upstream GPUI Kit/gpui-component or direct GPUI if needed. Verify package names, version compatibility, licenses and Windows build before adopting.
- std::fs, windows-rs, notify, GPUI executor and bounded background worker pools.
- serde/TOML for configuration, rusqlite for indexed/persistent data when necessary, tracing for diagnostics, crossbeam/parking_lot only where justified.
- image for image previews; libarchive for archive support (evaluate native packaging and optional reuse of AnAnArchiver); Everything SDK as optional Windows search provider with portable fallback.
- BLAKE3/SHA-256 for checksums; Fluent for localization; WiX/NSIS for installers; GitHub Actions for CI.
- Use a compatible pinned Rust toolchain, committed lockfile and reproducible scripts. Do not add all candidates in M0.

## Performance budgets (targets, not measured results)

On documented Windows SSD hardware, aim for warm startup <=300 ms, idle memory <=100 MB (record private/working-set metric), idle CPU <=1% (specify measurement interval and normalization), responsive scrolling at display refresh rate, 16.67 ms frame budget at 60 Hz and incremental browsing of 1,000,000 entries. Measure cold and warm startup separately, first visible batch, time to enumeration completion, peak RAM, input latency and frame-time percentiles. These are stretch budgets subject to baseline measurements; never claim them without evidence. No disk I/O may block the UI thread.

## Security and privacy

Local-first, no mandatory telemetry or network. Avoid logging sensitive paths unless opt-in diagnostics justify it. Treat filenames, archives, thumbnails and remote data as untrusted. Guard against traversal, recursive links, TOCTOU races, device names, collisions, oversized inputs and unexpected deletion. Preserve recoverability and test failure paths using temporary fixtures rather than user data.

## M2 file operations

The selection set uses shared ownership. Taking a snapshot costs one reference
increment. The operation worker builds a deterministic ordered collection of
native paths. A later selection edit can incur copy-on-write cost. The internal
clipboard owns those paths, so changing the current projection or location
cannot retarget the clipboard. Cut items remain dim until successfully moved.

The write dispatcher accepts eight waiting jobs and runs one at a time. Each
job has a TaskId and cancellation token independent of navigation. A bounded
16-event channel carries progress, conflicts and terminal results. Progress
samples are best-effort at 80 ms intervals after the initial update. A full
event channel applies backpressure to the worker for terminal and conflict
events. The UI never waits for disk or a conflict reply. Close requests cancel
pending work and defer closing until the user closes again after termination.

A task reports processed selection roots, copied bytes, skips, path effects
and contextual I/O failures. Size is known for a single preflighted transfer.
The worker collects affected parents before publishing the result. GPUI refreshes
an affected current location or schedules a refresh after a pending open. Only
the browser consumes navigation generations. Create and rename request selection
by the resulting native path if visible.

### Mutation policy

- Validate single names and reject rooted input, traversal, devices, trailing
  dots or spaces, unsupported prefixes and unsafe ancestors. New items use
  exclusive creation. Rename uses MoveFileExW without replacement.
- Reject links and reparse points during preflight. Check destination ancestors
  against the source directory ID. Limit depth to 256. Explicit Replace merges
  folders, refuses mixed types and cannot replace the source itself. Keep both
  finds a numbered name. The final move still refuses an unexpected collision.
- Record file ID, volume serial, type, length and modification time. Recheck
  after a conflict and before replacement. These checks reduce race exposure.
  They cannot lock an entire tree against a hostile concurrent writer.
- Stream regular file data in 1 MiB chunks into an exclusive sibling file.
  Flush, compare lengths, recheck identities and commit by rename. Verify staging
  ownership before cleanup and surface cleanup failure. A same-volume move
  first tries a non-replacing rename. Cross-volume moves and merges verify
  the complete selected root before removing its sources in postorder.
- Cancellation stops at cooperative boundaries. A blocking system call may
  finish first. Previously committed changes survive cancellation or failure.
  A multi-selection operation has no global transaction or undo guarantee.
- A worker STA owns IFileOperation and IShellItem for recycling. Request
  FOFX_RECYCLEONDELETE and refuse unsupported drives and Shell paths. There
  is no automatic permanent-delete fallback. Permanent removal is a separate
  confirmed command. ShellExecuteW receives the native path directly for Open.
