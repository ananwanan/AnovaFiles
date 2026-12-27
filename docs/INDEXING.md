# Local filename index on Windows

## Using the index

Press **Ctrl+Shift+F**, enter an absolute local folder in Root (blank uses
the current folder), open **Index** and add the folder. The first addition
creates the database. There is no automatic drive enrollment. Choose up to
32 independent folders on fixed or removable local volumes. Duplicates,
overlapping roots and reparse ancestors are rejected. Reparse entries may
appear in results but traversal stops there.

The manager shows the database location and size including sidecars, root
state, counts, last sync and any diagnostic. Follow scans in **Ctrl+J**.
Pause, resume or cancel the current scan there. Refresh and confirmed
rebuild both request full reconciliation. Disabling a root retains its
index but stops serving it. Re-enable to recheck. Confirm Remove to forget
one folder or Clear to remove all roots and compact the database. Neither
action removes source files.

**Privacy.** The per-user database at
`%LOCALAPPDATA%\AnovaFiles\Index\files.db` includes names, paths,
file identifiers, timestamps, attributes and sizes, including hidden
entries. File contents are excluded. It is local and unencrypted. Set
`ANOVA_DATA_DIR` to a private absolute local data directory before launch
to isolate session, task history and index together. A copy of this
profile can reveal sensitive filenames. Removing a root makes its rows
unsearchable and schedules storage reclamation. WAL, free pages, backups
and existing readers can retain old data. There is no secure erase.

## Search behavior

* **Auto** uses a ready root containing the whole requested scope. If
  coverage is absent or unusable before streaming starts, it gives the
  reason and searches recursively. A mid-stream failure ends the query
  with an error so two result sets cannot be silently mixed.
* **SQLite** requires a ready snapshot. **Recursive** uses the filesystem.
  **Everything** can send eligible search terms and roots to local IPC
  for traversal hints. It still enumerates and verifies live results.
  Everything is optional.
* Use plain text for a substring, Glob with a literal for exact matching,
  and Glob with a trailing `*` for a prefix. The shared Rust matcher applies
  case, wildcard, kind, extension, size, UTC date and hidden ancestry rules.
  Folder-only searches exclude descendants. Existing streaming and view
  limits apply (50,000 hits or 32 MiB accounted payload).
* Results are snapshots. Watch delivery, queued scans or concurrent writes
  can make a snapshot stale. Rerun after an invalidation or refresh the
  root. A hit carries the native path and a volume/file number pair. Checked
  actions revalidate the live object before use. A result cannot authorize
  a mutation by itself. Path-based Shell commands can still race changes.

## Storage and synchronization

The Windows adapter uses rusqlite 0.44.0 with bundled libsqlite3-sys
0.41.0, statement caching and progress hooks. Both Rust bindings use MIT
terms. The [SQLite engine](https://www.sqlite.org/copyright.html) reported
3.55.0. Bundling fixes the engine and FTS5 availability without a separate
SQLite DLL. In the December 20–22 Phase A measurements the Windows release
executable grew from 23,796,224 to 31,267,328 bytes, including archive codecs
and UI. SQLite's isolated contribution was not measured.

The index service owns the only writer and holds an exclusive profile
lease. Commands have eight slots and the UI event queue has twelve.
Nonessential progress can coalesce. The search lane opens a separate
read-only transaction per query, installs a cancellation handler and
bounds the parent cache at 256 entries. [WAL](https://www.sqlite.org/wal.html)
uses FULL synchronization, a 2,048-page auto-checkpoint and passive
checkpoints after reclamation. A long-lived reader can retain WAL pages.
Clearing also requests VACUUM and a truncating checkpoint.

Schema v1 stores roots as native UTF-16LE blobs and entries as parent
row IDs plus reversible components. Separate hard-link paths can share
the same object ID. Attributes encode file kind, directory and reparse
flags. Size and Windows creation and modification times are stored per
entry. Root records hold current and next generations, counts, status,
last sync and diagnostics. V2 adds the interrupted flag and object index.
V3 builds [external-content FTS5](https://www.sqlite.org/fts5.html)
postings and insert/delete triggers in the migration transaction.
Unrecognized or newer databases are rejected.

Name equality, literal prefixes and extensions use B-trees. Case-insensitive
literals of at least three characters use quoted trigram MATCH over the
Rust-folded text and a rowid join. Short substrings use instr. Case-sensitive
queries and globs without a usable prefix can scan. Bound parameters and
final Rust matching keep SQL metacharacters out of the search grammar.
See the [historical query plans and timings](validation/m9.6/fts.txt).

### Full scans

The writer arms overlapped `ReadDirectoryChangesW` before a depth-first
scan. It keeps up to 128 directory handles open without delete sharing.
This can temporarily block a rename or deletion of an active folder,
including during a pause. Before descent the worker checks the directory
identity and reparse attributes and refreshes timestamps from that handle.
Reparse entries remain leaves.

On supported volumes, `FileIdBothDirectoryInfo` returns native names,
file IDs, attributes, lengths and timestamps in 64 KiB buffers. Ordinary
files with usable IDs need no separate open during enumeration. An unknown
ID triggers an individual lookup. If the first request reports an unsupported
operation, the worker can use `read_dir` and individual identity checks for
that directory. A failed request partway through a listing ends the scan.

The first transaction commits up to 512 entries in an unpublished generation.
Later transactions commit up to 4,096 each with the same FULL synchronization.
The worker checks for cancellation every 32 entries during enumeration,
after each 512 inserts within a larger transaction and before publication.
A blocking filesystem call or commit can delay cancellation. Pausing at
a write checkpoint can keep a transaction open until resume or cancel. Cancelling
during insertion rolls back the open transaction. Earlier committed batches
remain unreachable and the previous generation stays on disk.

### Incremental updates

A cancelled or inaccessible scan cannot publish a partial generation as
ready. The worker checks changes collected during construction before
serving results. It polls every 160 ms while idle. Each 64 KiB notification
buffer yields at most 128 path hints. The writer coalesces hints and reads
current metadata. An incremental transaction checks up to 512 path components.
Renames, changed topology, ambiguous aliases, overflow
and malformed events trigger reconciliation. Unreachable generations are
collected in groups of 1,024 rows. Scans and cleanup serialize on the writer,
so another busy root can delay synchronization. A USN journal reader would
add volume and privilege constraints. The measured local workload did not
establish a need for it.

## Recovery

Every startup rechecks enabled roots, including interrupted scans and
changes while closed. Queries fall back during reconciliation in Auto.
An unavailable root retains its last data and is checked approximately
every five seconds while idle. Incomplete scans retry after about 30
seconds. A different object at the same path requires explicit re-enrollment.
A cancelled scan can be restarted with Refresh.

On a lock error, close the other writer or select a different profile.
On a full or read-only volume, restore space or access before retrying.
For corruption, close all instances and preserve the entire Index directory
including WAL and SHM together. Move that directory aside, restart and add
the folders again. Use a compatible newer build for a newer schema. The app
never silently discards a damaged catalog. See [M9.6 evidence](milestones/M9.6-REPORT.md).

## M10 lifecycle verification

The service now releases the writer lease before closing its event stream.
A client that observes disconnection can reopen the same database without
racing the retiring writer. The [mixed workload](validation/m10/mixed-io.txt)
repeats re-enrollment checks, root disappearance, rename bursts, cancellation
and rebuilds with other I/O active. It verifies the final database with
`PRAGMA integrity_check`. The [performance report](PERFORMANCE.md) separates
real NTFS query results from synthetic projections. An indexed name never
authorizes a mutation. Native source and destination checks still apply.
