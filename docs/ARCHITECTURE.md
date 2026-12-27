# Architecture and Product Design

## Product principles

Native GPU-rendered desktop UI; responsive interactions even under slow I/O; local-first data; familiar Explorer navigation with dual-pane and keyboard-first productivity; no web runtime. Windows first, then Linux and macOS after stable interfaces.

## Interface

Use a compact Zed-inspired design, dark and light themes, restrained borders and semantic design tokens. The shell consists of a title bar, tab strip, navigation controls (back, forward, up, refresh), editable breadcrumb/address field, search field, command toolbar, sidebar (Home, pinned folders, drives, network), central browser and status bar. Details view includes Name, Modified, Type, Size. Future layouts: icon grid with thumbnails and optional preview panel. Support resize, DPI, keyboard focus, accessible names, meaningful empty/loading/error states and localized strings. Do not simulate real capabilities in production.

### Interface language

At startup the Windows adapter reports whether the user's display language
is Chinese. The UI selects Simplified Chinese or English once per process,
honors the optional ANOVA_LANG override and sets the GPUI component locale.
The UI catalog translates labels at display time. Command dispatch, session
data, native paths, template tokens and clipboard data retain their original
values. Archive progress uses a loading flag and search invalidation tracks
indexed results separately from translated status text.

The same catalog supplies button hints, recovery actions and UI Automation
names. Recovery details in the clipboard and the journal retain the worker's
original text. On screen only the fixed label before each path is translated.
The Shell and its extensions control their own menu text.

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
attributes. The adapter uses non-following DirEntry metadata, cached at enumeration on Windows.
A removed path can briefly remain in a snapshot. Mutation preflight checks live objects. Opening a link to a directory requires explicit navigation.
Metadata races are reported as partial failures. Available size totals cover
visible regular files with size metadata.

Each visible pane has a lane for enumeration, filtering and sorting. Its mailbox
holds one pending request; replacement cancels active and queued work. Its
output holds four events, with up to 512 entries per batch. GPUI yields between
batches, rejects stale results by pane and request ID, and renders only the visible
`uniform_list` range. Initial rows arrive in enumeration order; the completed
projection sorts folders first. The file scrollbar shares the virtual list's
scroll handle. Wheel line distances use the detail-row height, and mouse Back
and Forward buttons dispatch the existing history commands. A projection job on the same lane handles changes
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
- image for image previews; dedicated ZIP, sevenz-rust2 and unrar-rs archive adapters (see M9.8); Everything SDK as optional Windows search provider with portable fallback.
- BLAKE3/SHA-256 for checksums; Fluent for localization; WiX/NSIS for installers; GitHub Actions for CI.
- Use a compatible pinned Rust toolchain, committed lockfile and reproducible scripts. Do not add all candidates in M0.

## Performance budgets (targets, not measured results)

On documented Windows SSD hardware, aim for warm startup <=300 ms, idle memory <=100 MB (record private/working-set metric), idle CPU <=1% (specify measurement interval and normalization), responsive scrolling at display refresh rate, 16.67 ms frame budget at 60 Hz and incremental browsing of 1,000,000 entries. Measure cold and warm startup separately, first visible batch, time to enumeration completion, peak RAM, input latency and frame-time percentiles. These are stretch budgets subject to baseline measurements; never claim them without evidence. No disk I/O may block the UI thread.

## Security and privacy

Local-first, no mandatory telemetry or network. Avoid logging sensitive paths unless opt-in diagnostics justify it. Treat filenames, archives, thumbnails and remote data as untrusted. Guard against traversal, recursive links, TOCTOU races, device names, collisions, oversized inputs and unexpected deletion. Preserve recoverability and test failure paths using temporary fixtures rather than user data.

## M2 file operations

The selection set uses shared ownership. Taking a snapshot costs one reference
increment. The operation worker builds a deterministic ordered collection of
native paths. A later selection edit can incur copy-on-write cost. The operation snapshot owns those paths, so changing the current projection or location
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
  exclusive creation. For local drive-letter paths, pin the parent chain
  with non-following opens. File creation, rename, stage publication and
  permanent removal use native handles and one validated leaf at a time.
  Rename always refuses a competing target.
- Reject links and reparse points during preflight. Check destination ancestors
  against the source directory ID. Limit depth to 256. Explicit Replace merges
  folders, refuses mixed types and cannot replace the source itself. Keep both
  finds a numbered name. The final move still refuses an unexpected collision.
- Read volume serial, file ID, kind, length, modification and change time
  from one handle. After each conflict verify source and destination
  again. Match the pinned parent to the original transfer destination ID.
  Verified removal binds the exact leaf. When removing a directory in
  postorder its timestamps may have changed, but its ID must still match.
- Stream regular file data in 1 MiB chunks into an exclusive sibling file.
  Flush, compare lengths and publish or discard through the same open
  handle. On approved replacement, record the backup path in the
  [recovery ledger](RECOVERY.md), move the verified old file to that
  sibling and attempt exclusive publication. On failure restore only
  into a free name. A failed restore or discard retains the backup and
  reports its path. Archives share this protocol. No whole-tree lock.
- A same-volume move first tries a non-replacing rename. Cross-volume
  moves and merges check the complete selected root before removing
  its sources in postorder. For each file, lock both sides and compare
  the data in 256 KiB chunks before discarding the source by handle.
  If data or identity differs, retain the source and report the error.
- Cancellation stops at cooperative boundaries. A blocking system call may
  finish first. Previously committed changes survive cancellation or failure.
  A multi-selection operation has no global transaction or undo guarantee.
- A worker STA owns IFileOperation and IShellItem for recycling. Request
  FOFX_RECYCLEONDELETE and refuse unsupported drives and Shell paths. There
  is no automatic permanent-delete fallback. Permanent removal is a separate
  confirmed command. The recycle call retains the pinned parents and
  a verified read handle with delete sharing. Shell path resolution can
  still race a same-user writer. ShellExecuteW receives the native path
  directly for Open. See [Windows safety evidence](validation/m10/safety.md).

## M3 workspace and lifecycle

The window owns the theme, places, session writer, operation worker and task
strip, prompts and clipboard display state. Its workspace owns an ordered list of
tabs with a stable ID, active side and divider ratio. Each tab has one or two
panes. Each pane owns its current location and history, options, directory
snapshot and projection, selection and anchor, generation, pending transition,
errors, scroll handle, editors and last focus. IDs come from a monotonic
window allocator. Reordering changes presentation order only. Duplicate and
reopen allocate new IDs, copy lightweight settings and start fresh selection.
Closing the last tab uses the native window close policy. Pending tasks
receive cancellation first. An idle window saves its session and exits. The strip pages around the active tab.

The two window-owned browsing threads serve left and right respectively.
Each accepts one pending replacement and publishes at most four queued events
including batches of at most 512 entries. Only visible panes can submit.
A new request cancels its lane's prior token. A tab change cancels both lanes,
invalidates their generations and reopens the new visible folders. Closing
the right side releases only its lane. Late events require a matching live
PaneId and generation, even when both panes have the same location. Discovery
is a window event on lane zero. No thread joins run during GUI dispatch.

Suspension evicts every inactive projection, index and source. Large old
views and stale completions are dropped on the background executor. A pane
retains at most 2,048 selected entries across suspension and reconciles by
native identity on completion. Larger selections clear on suspension, including
a sparse selection that would retain a large projection. Scroll
restores by approximate row, so a reordered directory can show different
files. Closed tabs retain only ten lightweight layouts. The editor pool
reuses GPUI Component 0.5.1 entities because their context menus retain a
strong editor reference. Each reuse installs fresh state and subscriptions.
At most 200 open pane editor pairs are needed, plus the startup placeholder.
The two visible directories, queued events and in-flight operations can
still consume significant memory. There is no fixed byte ceiling.

### M10 interactive enumeration and selection

The browser uses `Work::Browse` for both lanes. It streams up to four
512-entry batches of matching rows while opening. Refresh keeps the old
view visible and sends no intermediate rows. The worker still enumerates
every entry and builds the full filtered and sorted view. `Work::Open`
retains the complete batch stream for consumers measuring enumeration.
View construction folds each comparison name once, then reuses it for the
query and sort. The virtual list builds only the visible range.

Select-all and large contiguous selections reference the immutable
projection's native-identity map and a half-open span. Sparse edits use
copy-on-write addition and exclusion sets. Job snapshots retain membership
independently of later edits. On completion a lane intersects large
selections off-thread, then checks pane, generation and selection snapshot
before publication. Superseded results are retired off-thread. Small ranges
materialize immediately to avoid pinning a much larger view.

### M10 Windows presentation adapters

The application installs a window subclass for WM_GETOBJECT. The COM
provider reads a small owned snapshot of visible regions. It never
references GPUI entities or waits for a GPUI callback. Focus events are
raised after releasing the snapshot lock. WM_NCDESTROY disconnects the
snapshot and releases the subclass reference. See [accessibility](ACCESSIBILITY.md).

In an explicit profiling session the composition root starts a private
ETW logger. A GPUI canvas records paint state and time. Shutdown stops
the session and reports lost events. Tracing is disabled by default.
See [measurement protocol](PERFORMANCE.md).

Split view reserves 300 logical pixels per side at supported window sizes.
It hides the sidebar below 1,024 logical pixels. Pane-scoped element IDs
separate identical paths. Focus changes and mouse capture activate the pane
before list commands. The window toolbar and status follow the active side.

## Transfers and recovery

A direct transfer owns an immutable selection snapshot and destination.
The serial M2 worker builds a private path set and executes the existing
paste path, suppressing clipboard publication. Pending jobs record the
source PaneId. Task-scoped conflict replies survive tab switches and closure.
Completion checks affected parents against current and pending paths across
all tabs. Visible matches refresh, pending opens defer refresh, and hidden
panes reload on activation. Only a surviving origin at the relevant location
receives a create or rename selection. Matching remains lexical. Aliases and unavailable notification providers may require F5.

The Windows store reads %LOCALAPPDATA%\AnovaFiles\session.json on its own
thread. JSON v1 stores light, active and ordered tabs with side, ratio and
one or two panes. A pane stores paths as arrays of UTF-16 code units, cursor,
column (0 Name, 1 Modified, 2 Kind, 3 Size), descending, hidden and query.
An empty history requests Home. Histories retain the latest 32 entries,
including the current path and any forward entries. The reader limits input
to 8 MiB, 100 tabs, 32,767 units per absolute path and 32,768 bytes per query.
Only the selected tab starts enumeration. A missing location displays an
error and can be retried or replaced. Invalid or future data stays untouched
and disables saves until the file is repaired or moved aside.

A single pending save slot coalesces updates. The writer stages in the same
directory, syncs the file and persists by replacement. A partial temporary
file is ignored. Normal shutdown drains the writer after the GPUI loop.
A crash can lose the latest edits. M10 validates outgoing session snapshots
with the reader and checks for external changes before replacement.
No operations, prompts, clipboard, selections, full snapshots, closed tabs or
editor undo data are serialized in the session. The file is local and unencrypted.

### M10 write recovery

[Recovery](RECOVERY.md) uses a separate versioned ledger in the selected
profile. The operation worker opens recovery.lock without sharing and loads
recovery.json before accepting its first file mutation. The window and
advanced tool jobs share the service. The profile lease prevents concurrent
ledger writers. A second instance using that profile can browse but cannot
start managed file mutations. Corruption, a newer schema or a failed start
record prevents execution. The unconfigured headless worker used in tests
does not access the real profile.

The ledger contains at most 12 outstanding actions, with monotonic IDs and
up to three counted UTF-16 paths per action. A ticket goes live only after
the start record is flushed and published. A second transition records the
backup location before an exclusive rename moves the previous file. The
worker keeps the record after a failed rollback. A completed action removes
its ticket. A crash during completion can leave a conservative warning.
Restart treats every remaining record as unresolved. The UI receives the
oldest record, count and error through a replaceable one-slot channel.
Explicit review removes only that record by ID on a background worker.
Clearing task summaries never dismisses recovery evidence.

The session, task summary and recovery writers use a shared helper with
bounded non-following reads of profile files, flushed same-directory stages
and exclusive first publication. On replacement the worker compares the
last observed bytes before each rename attempt. An intervening edit stops
the write. This assumes a trusted private profile. It cannot exclude an
external writer racing between the comparison and the rename. Profile
data is unencrypted. No recovery path is executed, automatically restored
or scavenged at startup.

## M4 platform ownership

GPUI 0.2.2 implements HasWindowHandle in src/window.rs. The Windows backend
exposes the HWND, calls OleInitialize in platform/windows/platform.rs and
registers an OLE target when constructing WindowsWindow. The app reads the
borrowed Win32 handle through raw-window-handle 0.6.2. The backend hardcodes
copy and converts paths through String. On the same STA, installation
replaces that registration once with a window-local IDropTarget. GPUI still
revokes the active registration before DestroyWindow. Failed registration
leaves Paste available. Recheck this contract before changing GPUI.

Painted pane and tab bounds supply physical client coordinates and native
destination paths. Drop copies a bounded CF_HDROP block, releases its medium,
then a single consumer decodes UTF-16 off-thread. A one-slot queue limits
handoffs. The serial M2 engine owns conflicts and source removal. Shift
requests move, Ctrl requests copy, unsupported combinations decline.
An accepted move returns NONE and offers Performed DropEffect NONE to avoid
source deletion while the job is outstanding. See [Shell transfer scenarios](https://learn.microsoft.com/en-us/windows/win32/shell/datascenarios).
The advisory SetData can fail on a read-only source. Drag acceptance does
not guarantee task completion. Outbound path parsing runs on a temporary STA.
Owned PIDLs reach the window thread via a bounded channel. A one-shot timer
starts SHDoDragDrop outside GPUI dispatch. No second deletion follows it.

Clipboard jobs use a sequence check while open and 64 MiB bounded Unicode
DROPFILES plus Preferred DropEffect. The worker releases the clipboard before
filesystem work. A cut republishes only unresolved paths if ownership still
matches, or clears a completed cut. No virtual descriptors or delayed file
rendering. Treat source paths as untrusted. Names can still be replaced
between enumeration and operation. For search clipboard jobs the
operation worker keeps one bounded checked selection until replaced
or invalidated. Pasting the same sequence revalidates each original
entry, including after earlier conflicts. External clipboard updates and
process restart break that association. Clipboard access can fail under
contention.

[Classic menus](SHELL-INTEGRATION.md) reuse one bounded STA per window.
Each invocation has an owned temporary popup HWND, screen
coordinates converted from GPUI pixels and a scoped subclass for IContextMenu2
and IContextMenu3 messages. The canonical Delete verb opens the app's Recycle Bin
confirmation with the selection captured when the menu opened. Selection above 2,048 uses app commands.
Shell extensions are arbitrary in-process code. They have no isolation,
cancellation deadline or general M2 safety guarantees.

Before forwarding a measure or draw notification, the subclass checks the
live menu item ID, opaque item data and either `MFT_OWNERDRAW` or a callback
bitmap. Measurement searches the owned menu tree because Windows omits the
menu handle. Drawing also requires that the supplied handle belongs to the
current popup and that the matching item still exists in that specific menu.

The [independent provider probe](validation/m9.7/provider.ps1) builds
ContextMenuMaster from pinned upstream sources. A registration-free COM
manifest activates the extension only in a separate test process. The probe
uses an AnovaFiles window as owner and exercises the native popup adapter.
It checks the owner-draw flag, returned dimensions, pixels in the text area,
submenu navigation, cancellation, focus, handle lifetimes and the provider's
`DllCanUnloadNow` response. The extension is confined to the test directory.

The existing browsing lanes arm nonrecursive FindFirstChangeNotificationW
before enumeration. A signal invalidates the whole view, so individual
records, rename pairs and overflow buffers are unnecessary. Idle lanes check
at 160 ms intervals, wait for a quiet interval or two seconds of churn and
probe directory availability every five seconds. An operation refresh replaces
the old signal. Late notices use the same pane and generation checks as
batches. Full rescans can still be expensive under sustained writes.

The virtual list maps each row to one detail or three grid tiles. A dedicated
worker serves IShellItemImageFactory requests (96 queued, eight results).
Visible paths, size, mode and a weak snapshot identity deduplicate requests.
Retiring a pane invalidates pending results. The LRU holds at most 192
entries of up to 256 x 256 x 4 bytes each (48 MiB of cached pixel data).
Eviction releases the GPUI image. The bound excludes provider allocations,
in-flight results and GPU overhead. Native calls already in progress cannot
be preempted. The optional grid field defaults to false in session v1.

Completed Ctrl+A shares the projection index by Arc. Copy-on-write editing,
refresh intersection and selecting during enumeration can still take linear
time. A queued operation retains the old set even when later rows arrive.

## M5 scheduling and history

The M5 worker supersedes the M2 dispatcher. Operations owns eight queue
slots, a one-slot wake channel and one serial consumer. Submission moves
the specification and returns its ID and control handle. A per-task mutex
protects transitions. Cancellation signals the pause condition variable.
Conflict decisions have a fresh one-shot channel and are checked every
20 ms. Progress samples are rate limited to 80 ms when the 16-event
channel is empty. Conflicts and terminal results use backpressure.
Queued removal sends a terminal result immediately when space permits,
otherwise the cancelled job drains in order. Shutdown cancels and drains.
Consumers must continue receiving or drop their endpoint.

Progress counts top-level roots. Transfer and deletion outcomes index the
committed effect and error vectors. A skipped descendant marks its root
skipped even if some children committed. Speed averages bytes written
over elapsed wall time including waits. ETA assumes that average holds.
Single trees use a streaming preflight. Multiple regular copies up to
4096 roots get a checked sum. Other totals can remain unknown. Transfers
limit depth to 256 and preflight to one million entries per root. Delete
validation and deferred move removal retain per-item metadata. Memory
also scales with selected paths, effects and errors.

The worker loads version 1 JSON (32 KiB read limit), writes an active
operation kind before execution and replaces it with a summary before
terminal delivery. Named temporary files in the same directory are
synced and persisted over the destination. A leftover active marker is
shown as interrupted. Queued work and immediate removals are volatile.
The file contains up to 32 summaries and no paths, error text or replay
instructions. The local profile supplies access control. No encryption,
interprocess merge, guaranteed durability, restart resume or undo.
Invalid history stays untouched until explicit idle clearing. The UI
holds up to 32 error or skip details and 32 retry candidates in memory.
Retry checks file ID, volume, size and modification time before copying
with fresh conflict state. These checks cannot eliminate filesystem races.

## M6 preview

The shell owns one active-pane preview lane. The lane runs independently
of the task queue, Shell artwork extraction and navigation. Each render
compares the focused pane, generation and native file path with the active
request. A changing selection, suspended pane, tab switch or closed panel
cancels the token. Each submission advances a serial including page changes
and media controls. The receiver compares the complete request before
publishing. Panel and receiver release images through GPUI's drop_image.
Only explicit visibility and width persist. Version 1 sessions without the
new fields default to hidden and 360 logical pixels.

One worker uses replaceable capacity-one request and result channels.
A 100 ms debounce precedes reads. Cancellation is cooperative between
chunks, decode stages and samples. A blocking OS or codec call can delay
a newer request. Shutdown cancels without joining on the render thread.
The worker checks regular-file metadata, uses OPEN_REPARSE_POINT on Windows
and rechecks length and timestamps before publishing. A directory watcher
advances the navigation generation. Ancestor substitution and equal-stamp
races remain possible. Normalization is not relied on for security.

The FIFO cache compares exact bounded bytes and original length, so a hit
still requires reading the prefix. Up to 256 entries share 128 MiB of
accounted input, decoded content, line indices and per-entry overhead.
Images over 32 MiB including input bypass admission. PDF and media bypass it.
This is a payload budget. Decoder temporaries, display buffers, GPU textures
and platform overhead are separate. The image crate (already locked at
0.25.10, MIT OR Apache-2.0) receives a 256 MiB decoder allocation limit.
Some codecs apply best-effort limits. Syntax coloring is lexical and runs
on bounded slices of visible rows only. Long lines pan in eight-byte steps.

### Windows providers

The existing windows 0.61.3 bindings (MIT OR Apache-2.0) expose OS components.
[Windows.Data.Pdf](https://learn.microsoft.com/en-us/uwp/api/windows.data.pdf.pdfdocument)
accepts an in-memory stream and supports [page render options](https://learn.microsoft.com/en-us/uwp/api/windows.data.pdf.pdfpagerenderoptions).
It avoids a separate [PDFium build](https://pdfium.googlesource.com/pdfium/+/main/README.md),
binary servicing and [redistribution notices](https://pdfium.googlesource.com/pdfium/+/main/LICENSE).
Each page request reopens a bounded snapshot. Render at most 800 requested
units on the long edge and reject actual PNG output above 16 MiB or 1600
pixels per edge. These post-render checks cannot constrain WinRT internals.

[MediaPlayer](https://learn.microsoft.com/en-us/uwp/api/windows.media.playback.mediaplayer)
handles WAV playback at player volume 0.3. The [Media Foundation Source Reader](https://learn.microsoft.com/en-us/windows/win32/medfound/source-reader)
returns RGB32 for H.264 video from an in-memory stream. Validate format changes,
crop bounded macroblock padding and deliver at most one frame every 80 ms of
media time, up to 300 source samples. No codec distribution, autoplay, file
association launch, script evaluation or external player. Only selected MP4
brands are recognized. [System codec availability](https://learn.microsoft.com/en-us/windows/win32/medfound/supported-media-formats-in-media-foundation)
and audio output are required. Native parsers run in process without hard
time or memory isolation. Keep Windows updated.

## M7 filename search

One window owns one replaceable search lane. Submission cancels the
previous token and replaces the capacity-one pending request. A detached
thread walks one root depth first with up to 128 open iterators. It checks
non-following metadata before descent, prunes hidden directories and skips
reparse points. A failed root is fatal. Later failures retain one example
and a counter. Link swaps between checks and OS calls remain possible.

The provider streams into a collector. It publishes the first hit immediately,
then up to 512 at a time or progress at a 60 ms checkpoint. Four events fit
in the channel. A full queue retries after 2 ms while checking cancellation.
Stop invalidates delivery immediately. A native call can outlast cancellation.
Closing the window drops the sender and cancels without joining. Pane and
search IDs reject obsolete events. The worker caps accepted entries at
50,000 or 32 MiB per snapshot, counting path and name capacities, FileEntry
and a 64-byte allowance. Projection maps, temporary sort keys, queued
snapshots and allocator overhead add memory outside that budget.

The focused pane streams rows into its virtual list. At completion or Stop
the ordinary background projection sorts and filters shared entries without
arming a watcher. The other pane can browse independently. A new search
stops the previous one even across panes. Switching tabs evicts results.
The form is shared within the window. Only normal browsing history and
view preferences persist. File-list bindings stay outside editor and modal
contexts. Existing preview generation checks continue to apply.

Operations retain the original native paths. Search clipboard transfers,
deletion, rename, Shell menu construction and file opening check live
metadata on workers. Size, type and modification time cannot identify
every replacement. Indexed hits also supply the file ID. Rename,
batch preview, classic ZIP, delete and transfer recheck selected hits
on workers. Clipboard paste uses the sequence policy above.
Completed mutations affecting overlapping paths invalidate results. More
than 128 affected parents invalidate conservatively. External changes,
case aliases and Shell changes may still require a fresh query. Display
matching uses Unicode lowercase and replacement characters for malformed
input. Native path clipboard text uses UTF-16 directly.

### Everything and persistent indexing

The optional Windows adapter uses the documented
[IPC](https://www.voidtools.com/support/everything/sdk/ipc/) directly.
The [SDK](https://www.voidtools.com/support/everything/sdk/) describes
x86 and x64 clients and a running background instance. The
[author's licensing statement](https://www.voidtools.com/forum/viewtopic.php?t=6687)
identifies the SDK as MIT. No SDK code, DLL or executable ships with the app.
The reviewed SDK ZIP had SHA-256
`F5716D9513CCE6B462B5170A0A2E7E081E191D9BCAC6774F5DECC061497DF443`.
Only Windows x64 was exercised.

With explicit opt-in the worker looks for the default notification window,
checks version 1.4 or newer within major version 1 and database readiness,
then requests at most 128 Unicode records using COPYDATAQUERYW. Each
synchronous send has at most 60 ms of requested wait within a 200 ms
budget. The message-only reply window is destroyed on return. The poll
checks cancellation every 2 ms. OS dispatch can extend the wall time.
The endpoint is discovered by class name and is not authenticated.
Enable only on a trusted local desktop. It sees the root and search term.
Unsupported syntax, no endpoint, malformed data, timeout or no useful
matches leave the ordinary traversal order in place.

Only parent paths within the root contribute first-component hints.
Replies over 1 MiB are discarded. Up to 128 non-priority top-level
directories can be postponed. No returned path becomes a result or an
argument to a file operation. Every subtree still needs live enumeration,
including those omitted by the index. The same filters and budgets apply.
This hybrid cannot guarantee a speedup or instant indexed results.

### M9.6 persistent filename search

M7 deferred a private catalog because it adds retention, migration and
reconciliation costs. [The local index](INDEXING.md) now runs on a
dedicated writer with an exclusive lease, versioned SQLite WAL generations
and a recursive Windows watcher per enabled root. A query runs on the
existing search lane against an independent transaction. Candidate lookup
uses B-trees or trigram postings. Both providers share the final matcher
and the same bounded result stream. The optional FileEntry identity supplements
the native path for checked operations. Root availability, publication state
and selection validation are independent checks.

The writer enumerates each open directory with `FileIdBothDirectoryInfo`.
Each of at most 128 active directories has a handle opened without delete
sharing and up to 64 KiB of aligned record storage. The reader validates
record extents, alignment and counted UTF-16 names. Regular files usually
supply their identity and metadata directly in the batch. Unusable file
IDs trigger individual lookups. Before descending, the writer checks the
child handle's type and identity and refreshes directory metadata. Reparse
points remain leaves. An unsupported first query can fall back to
`read_dir`. A later failure stops the scan to avoid mixing two listings.

The first transaction commits up to 512 entries. Subsequent transactions
write up to 4,096 entries with WAL synchronization set to FULL. The worker
checks cancellation every 32 entries during traversal and every 512 inserts
within a large transaction. Cancellation rolls back any open transaction.
Committed batches remain private to a pending generation until the scan
finishes and the root identity is checked again. The service checks pending
watcher changes before serving the new generation as ready.

## M9.8 archive extension

[Archive adapters](ARCHIVES.md) retain M8 browsing and strict ZIP writes.
The browser also accepts 7z, RAR4 and RAR5 catalogs and holds identities
for all volumes. It maps selections to snapshot ordinals and supports
bounded in-memory Quick Look. Test, advanced creation and extraction are
immutable M5 jobs. They reopen and revalidate the sources. Staged bytes
and handle-relative publication keep codec code separate from destination
authorization. These commands can use pinned existing destination folders
and explicit conflict decisions. The M8 shortcut rules below apply to
the original ZIP operations. Physical session locations remain authoritative.

## M8.1 ZIP browsing

The physical pane remains the return location. Its ZIP browser holds a
separate cursor over at most 256 directory node IDs. Forward can reenter
the retained snapshot from disk. A new physical Open or Back discards
that branch. Session persistence stores physical locations only. ZIP mode
takes over the tab, including in split view. Its virtual list handles
navigation and selection locally. Physical command submission and drop
targets reject active ZIP panes. A member never becomes a FileEntry.

The snapshot owns one same-file handle and all raw members in ordinal
order. Directory keys use parent node and raw component bytes. The first
explicit directory supplies the ordinal for a merged node. Files always
get separate nodes. The temporary key map borrows bytes. Two sorted
child-ID lists support direct traversal in either direction. Each load
gets a fresh Arc token. Results and row clicks require that generation.
GPUI background work admits two simultaneous scans or checks, coalesces
progress in one slot per load and returns one complete catalog. Closing
or replacing the pane retires its token. Cancellation checks run between
read chunks, members and nodes. A blocking OS read or individual sort
can delay cancellation.

The original handle supplies size and modification time before parsing
and at validation. Reopening the path checks file identity and metadata
after indexing and about every two seconds thereafter. Detection clears
the listing and selection. Polling has a race window. In-place edits
preserving length and timestamps, delayed timestamp updates and weak
filesystem IDs can escape detection. No payload hashes or integrity
checks are performed during classic ZIP listing. These snapshots cannot authorize extraction.

## M8 ZIP writes

PackZip and UnpackZip carry immutable selections into the M5 operations queue.
The worker opens inputs read-only with write and delete sharing denied.
Directory browsing metadata never supplies write authorization. The worker
reparses the source, validates both header sets, rejects unsupported
features and plans a bounded tree before creating the destination.
Each directory ID has an earlier parent. A native relative lookup receives
one validated component. Drive ancestors and job-created folders stay open
without delete sharing. Existing directories are never adopted for extraction.

Exclusive temporary files are staged next to the archive or inside the new
extraction root. Their handles deny sharing. Decompression checks actual
output before each write, requires stream end and matches lengths and CRC.
The Store writer seeks back to set CRCs, flushes and reads the catalog and
payloads again through the same exclusive handle, comparing against fresh
source CRCs. Publication uses handle-relative rename with replacement off.
On failure only still-owned handles are marked for deletion, children first.
The task reports published paths and cleanup errors. There is no job-wide
transaction, crash scavenging, ACL isolation from administrators or integrity
guarantee against hostile processes running as the same user.

## M9.1 batch rename

The editor retains a selection snapshot and up to 32 ordered rules. A
single consumer debounces requests for 150 ms with one replaceable queued
request. Each edit replaces the generation token and invalidates Apply.
The worker uses a weak token to stop superseded work. Publication compares
token identity again. The virtual list filters by plan indices.

Core sorts by native path, compiles each expression once and computes
names with one UTC date per plan. It rejects unsupported native names,
invalid Windows components, overflow and duplicate targets. Limits include
255 UTF-16 units per component, 32760 per path and 4096 bytes per rule
field or intermediate name. Unicode uppercase keys conservatively identify
dependencies and can reject distinct names. The Windows adapter checks
actual destinations by handle and refuses unknown or case-sensitive
directory semantics. Distinct selected paths with the same identity
are refused. Only local fixed and removable drives are eligible.

M5 serializes jobs. The worker pins the parent chain and opens each
changed source with DELETE access and without write or delete sharing.
It compares volume and 128-bit file ID, creation, change and write times,
length and kind. The file stamp is not a content hash. Existing mapped
writes and malicious metadata manipulation remain outside the guarantee.
Each rename uses a root-relative single component with replacement off.
Independent targets move directly. For dependencies, including case-only
changes, all changed names move to temporary siblings before publication.
Failures reverse published moves and staging in reverse order using the
same handles. Complete success produces an inverse plan which re-enters
the same checks. An intervening edit or a rolled-back attempt can change
timestamps and invalidate a later Undo. Session history persists summaries
only. Cancellation is cooperative and can wait for a sort or OS call.

### Batch recovery

Before moving anything the worker flushes a new sibling JSON Lines file
named `.anova-rename-<pid>-<time>.jsonl`. The header identifies the parent
and volume. Each mapping gives the source file ID, original name, optional
stage and target name. Subsequent zero-based step and restore records
may lag disk state after interruption. A successful operation or complete
rollback normally removes the journal. Partial rollback preserves it.

1. Stop other writers. Preserve the journal, temporary files and directory
   contents. Never remove a file just because it has a staging prefix.
2. Verify the parent and volume before inspecting each mapping. Compare
   Windows file IDs at the original, stage and final names against the
   recorded byte arrays. Treat missing, conflicting or ambiguous IDs as
   unresolved. Do not execute paths from an untrusted journal.
3. After backing up, move verified items to unused sibling names to break
   cycles, then restore their original names only if free. Keep each
   occupied name intact. Seek manual assistance for any mismatch.
4. Verify names, contents and identities before archiving the journal.
   Startup never replays it or deletes orphans. This is best-effort recovery
   without a power-loss or multi-file atomicity guarantee.

## M9 native tools

Core validates digests, relative manifest entries and duplicate filters.
The Windows adapter opens components relative to pinned local directory
handles and rejects reparse points. It uses ordered iterative traversal,
file ID and timestamp snapshots and a 256 KiB streaming buffer. The
scanner reuses a pinned parent chain across sibling lookups. It validates
components without path-based probes through untrusted ancestors.
Directory IDs prevent cycles. A job accepts up to one million entries
and one million digest rows.

For checksum, duplicate and disk usage scans, the traversal worker reads
ahead up to 128 consecutive sibling files while collecting the first 128
rows and up to 512 thereafter. Batches of 64 or more start up to four
inspection threads, reused for that walk. Each has one request slot and one
reply slot. They share the pinned parent chain, inspect individual leaves
by handle and return metadata or per-file errors in submission order.
`FileBasicInfo` supplies attributes and timestamps. `FileStandardInfo`
supplies length, link count and allocation when available. The traversal
worker discards pending replies before inserting children if a file has
become a directory. Before listing a folder it compares the pinned directory
ID with the inspected ID to reject replacements. A broken worker channel
aborts the walk. Cancellation is checked between files and after draining a
batch. The walk joins its threads off the UI thread.
Later reads and mutations revalidate the selected objects.

Manifest verification pins the selected manifest directory and accepts up
to 8 MiB and 100,000 lines.
Hashing uses RustCrypto, crc32fast and BLAKE3. Cancellation between
chunks leaves unprocessed checksum rows explicitly cancelled.
CSV, JSON and relative BSD reports are written incrementally.

Duplicate detection drops unique sizes, hashes candidates with SHA256 and partitions
each bucket by comparing bytes to representatives. Hard-link aliases are
excluded. Review and execution compare again and hold the retained file
open across the Shell recycling request. The target opens for read and delete without write or delete sharing.
An exclusive handle rename transfers it into a new random sibling folder.
The worker pins both directory chains, checks the staged ID and metadata
and holds a read handle allowing delete while Shell recycles that leaf.
The original path is never handed to Shell. A hostile same-user process
with access to the stage can still race a path-based Shell API. There is
no permanent fallback. Failed restoration never replaces a competing file.

Directory totals aggregate in reverse traversal order. A hash map resolves
parent row positions by native path. Logical bytes count
each name. The first ordered path for a physical ID gets its reported
FileStandardInfo allocation. Sparse and compressed files use the
FileCompressionInfo byte count. Folder totals carry a count of
inaccessible or excluded descendants. The traversal stack supplies
live recursive logical bytes by subtracting entry counters.
Unknown allocation propagates up. Excluded entries, inaccessible
paths, metadata, compression and volume accounting can produce gaps.
Drive capacity is separate from scanned totals. Reports use a flushed temporary sibling and no-clobber publication.
An explicit replacement binds the destination stamp, moves the old file
by handle to a temporary backup and restores exclusively on failure.

A GPUI background job owns scan work. A second scan can replace one
running scan. The old generation is cancelled and its status and result
are rejected using the identity of the shared cancellation token. A one-slot channel
coalesces status and an atomic flag requests cancellation. Hide resumes
the same session on reopen. At most two scan jobs may overlap during replacement. Progress
events carry up to 64 rows, including active ancestors during disk scans,
with one pending batch. The worker owns filtering, map ranking and report
generation. The shell holds a shared immutable scope for F5 replay.
Final results are virtualized but resident in memory. Stable sorting
uses runs of 1024 rows and cancellable merge passes. A bounded heap keeps the
48 heaviest rows. Native binary treemap subdivision divides the longer
axis near half the current weight. Tiles smaller than one percent and
the tail are combined. GPUI recalculates this bounded geometry on resize,
using path-based colors and a separate selected border. The task center displays
the current job separately from the mutation queue. M5 allocates IDs
and journals starts and completions through a bounded channel on its
existing worker. A transient Windows conflict during atomic history
replacement retries the same flushed temporary file with at most six
delays totaling 63 ms. Persistent failure preserves the earlier journal
and reports a history error. Recovery reports interrupted work without
replaying it.
Closing requests cancellation and waits for a subsequent close attempt.
