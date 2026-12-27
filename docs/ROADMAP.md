# Roadmap

M0 passed its mandatory checks as recorded in the [M0 report](milestones/M0-REPORT.md). M1 implementation and acceptance are tracked in the [M1 milestone](milestones/M1.md) and [M1 report](milestones/M1-REPORT.md). Each milestone requires a reproducible build, tests, documented limitations and an acceptance report. Begin the next milestone after the current milestone passes its mandatory checks.

| Milestone | Scope | Acceptance |
| --- | --- | --- |
| M0 | Project foundation | Native GPUI window, shell skeleton, themes, reproducible Windows build, headless core tests and CI |
| M1 | Local browsing | Drives, directory navigation, history, editable address, virtualized details view, batched enumeration, stable selection, sort/filter, recoverable errors |
| M2 | Basic file operations | Create, rename, copy, cut/paste, move, recycle/delete with confirmations, conflict policy, cancellable worker tasks and temporary-fixture tests |
| M3 | Tabs and dual panes | Independent navigation/selection, tab lifecycle, split panes, cross-pane operations, session persistence |
| M4 | Native Windows integration, [Live updates and Shell integration](milestones/M4.md) | [M4 evidence](milestones/M4-REPORT.md), COM, DPI and Windows CI |
| M5 | Full task engine | Progress aggregation, queue, cancellation, supported pause/resume, retry, partial failures, operation history |
| M6 | Preview | Text, code, images, PDF and supported media with bounded async loading |
| M7 | Search | Cancellable recursive search, optional Everything, portable fallback and indexing |
| M8 | Archives | ZIP/TAR/7z/RAR where supported, archive browsing, safe extraction, creation for supported formats |
| M9 | Advanced tools | Batch rename, duplicate detection, checksums, disk usage analysis |
| M9.6 | [Opt-in index](milestones/M9.6.md) | Persistent SQLite, reconciliation, query parity and recovery |
| M9.7 | [Native menus](milestones/M9.7.md) | Native routing and a verified third-party owner-drawn item |
| M9.8 | [Archives](milestones/M9.8.md) | Built-in 7z and RAR reads, 7z creation, passwords and volumes |
| M9.9 | [Integration](milestones/M9.9.md) | Historical features, local checks and exact-revision Windows CI |
| M10 | Release hardening | Million-entry benchmarks, recovery, accessibility, installers, security and stability regression |
| M11 | Linux port | Native platform adapter, filesystem semantics, packaging and desktop integration |
| M12 | macOS port | Native platform adapter, file associations, packaging and desktop integration |
| M13 | Remote providers | SFTP/WebDAV/SMB with credentials, capability model, cancellation and error handling |
| M14 | Extensions | Versioned plugin/command/provider interfaces, permissions and extension lifecycle |

M8 delivers classic ZIP browsing, bounded Store/Deflate extraction and
Store creation on Windows. See [acceptance](milestones/M8-REPORT.md)
for supported inputs, evidence and deferred checks. See M9.8 for subsequent formats.

## Owner revision, 2026-12-20

Phase A restores all three historical requirements. [Track the gate](validation/m9.9/progress.md).
Complete M9.6 through M9.9 before opening Phase B. Any unresolved mandatory
gate blocks M10, including a missing qualifying third-party menu.
M10.1–M10.8 cover performance, resources, recovery, filesystem safety,
accessibility, stability, Windows distribution and release acceptance in order.
M11 requires acceptance of the Windows delivery and separate implementation scope.

### Windows release hardening

Phase A passed the exact delivery and merge checks recorded in the
[M10 report](milestones/M10-REPORT.md). M10 is COMPLETE for Windows x64
on a [verified delivery](validation/m10/hosted.ps1) under the
[owner's extended-test waiver](milestones/M10.md#owner-decision-2026-12-27).
The two measured five-minute workloads and the three waived durations
are listed separately in the [validation record](validation/m10/progress.md).
The release branch targets Windows x64 MSVC. Distribution tests do not publish
a tag, change the default file manager or authorize another platform.

### Windows validation, 2026-12-26

The [consolidated M9 report](milestones/M9.9-REPORT.md) records the
Windows acceptance matrix and exact-revision CI requirement for COMPLETE.
ContextMenuMaster v0.7 supplied a genuine owner-drawn item. The Shell report
records limits for other handlers. The paired 100,000-file measurements
include disk usage, first publication and index rebuild.
The [index](INDEXING.md), [Shell adapter](SHELL-INTEGRATION.md) and
[archive capabilities](ARCHIVES.md) describe the implemented scope.

## Priority

[M9 Advanced tools](milestones/M9.md) covers M9.1 Batch Rename, M9.2
checksums, M9.3 duplicate detection and confirmed recycling, M9.4 disk
usage and M9.5 shell and task integration. Track
[Windows acceptance](milestones/M9-REPORT.md) separately from delivery.

P0: reliable browsing, navigation, selection, file operations, tabs and change notifications. P1: dual-pane, system integration, task management, previews and search. P2: archives and advanced tools. P3: remote providers and extensions. Optional local AI features require a separate design proposal; they are not core requirements.

## Release gates

Use temporary directories for file tests, avoid modifying user files, measure performance with disclosed hardware and dataset, test 100%, 125%, 150%, 200% DPI, and record PASS/FAIL/BLOCKED/NOT RUN. Include regression tests for stale navigation results, Unicode, inaccessible directories, long paths, links and failures as features arrive.

M2 implementation and evidence are tracked in the [M2 plan](milestones/M2.md)
and [M2 report](milestones/M2-REPORT.md). M3 implementation and evidence are tracked in the [M3 plan](milestones/M3.md)
and [M3 report](milestones/M3-REPORT.md). M3 requires verified safe operations,
native Windows interaction at all four scales, stress regression evidence and
passing local and hosted validation.

M4 passed under the revised scope (third-party owner drawing deferred). [M5](milestones/M5.md) validation is recorded in the [M5 report](milestones/M5-REPORT.md).

[M6](milestones/M6-REPORT.md) passed on the declared Windows subset.
[M7](milestones/M7.md) delivers recursive search with optional Everything
ordering hints. [Evidence and outstanding limits](milestones/M7-REPORT.md)
track the deferred SQLite index. M7.6 covers search interaction and validation. The maintainer deferred M7.4 indexing without blocking M8.
[M8 Archives](milestones/M8.md) passed for the documented Windows ZIP subset.
[M9.6](milestones/M9.6-REPORT.md) records local SQLite acceptance.
M10 covers the deferred private ETW tracing and junction replacement stress
with external sentinels during ZIP, 7z and RAR publication.
