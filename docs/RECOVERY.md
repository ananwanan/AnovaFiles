# Recovery on Windows

If a file operation stopped unexpectedly, **stop other writers and keep
both the source and destination**. Make a separate backup before changing
anything. A filename, a timestamp or the presence of a stage alone cannot
establish ownership. A completed copy can coexist with its source.

## Review interrupted work

1. Open **Tasks** with **Ctrl+J**. A recovery indicator remains visible
   while an outstanding record or a profile error needs attention. The
   first card shows the oldest unresolved action and the number remaining.
2. Choose **Copy details** (**Alt+Shift+D**) for diagnostic text, including
   its UTC start time, available paths and operation-specific advice.
   These details can contain private filenames. Check the clipboard before
   sharing. The text is for inspection only. Native paths remain encoded
   as UTF-16 in the ledger. A multi-item job may show only one source.
3. Inspect the affected places using the guide below. Check every output
   in a multi-item operation, including any outputs previously reported as
   successful. Compare contents, identities and the intended selection
   before deciding which copies to keep. Preserve unresolved files.
4. Choose **Review**, then **Mark reviewed**, or press **Alt+Shift+R**
   twice. This dismisses only the displayed record. It never deletes files,
   restores a backup, replays a job or authorizes an overwrite. **Ctrl+J**
   closes the panel without confirming a pending review. **Clear history**
   clears ordinary summaries and in-memory retry candidates independently.

A crash can occur after publication but before a completion record is
flushed. An interrupted result therefore means the outcome is unknown.
An interrupted review can show the same card again. A second acknowledgment
of the same ID has no effect on later records.

## Inspection guide

| Action | What to check |
| --- | --- |
| Create or rename | Check the intended name and original name. Verify identity before trying another rename. |
| Copy or move | Inspect all sources and destination folders. A cross-volume move can leave both copies. Compare lengths and bytes. Keep any `.anova-*.tmp` file, especially a recorded replacement backup. A committed file can coexist with an older backup. |
| Batch rename or Undo | Keep the sibling `.anova-rename-*.jsonl` and every temporary name. Use the [file-ID mapping and reverse steps](ARCHITECTURE.md#batch-recovery). Never run commands from a journal. |
| Archive creation | Retain inputs. Check all parts, test integrity and verify membership before relying on a new archive. |
| ZIP, 7z or RAR extraction | Keep the source archive and any stages. Compare the published subset against the catalog and the selected entries. Use a new empty destination for a separately approved retry. See [archive limits](ARCHIVES.md). |
| Duplicate cleanup | Verify the retained copy before considering any cleanup. Check the recorded `.anova-recycle-*` directory and the Recycle Bin. A restored item can return to its stage. Move it to a verified free name only after checking identity. |
| Report export | Inspect the destination, `.anova-*.tmp` stage and possible sibling `.anova-export-*` backup. Keep the previous report until the newly published result is verified. |
| Delete | Check the original location and the Recycle Bin. A separately confirmed permanent deletion may require an independent backup. |
| SQLite indexing or migration | Open Search, then Index. Pending generations stay private. The index checks schema and root identity and reconciles interrupted scans. Preserve the database, WAL and SHM together while closed before repairing corruption. See [index recovery](INDEXING.md). |
| Configuration and session | Verify tabs, folders, theme and preview preferences. The last coalesced edit can be lost. Preserve an invalid or future `session.json` and inspect it while closed. Repair it or move it to a safe location before restarting with a fresh profile. |

## Profile errors

Installed builds normally use `%LOCALAPPDATA%\AnovaFiles`. A configured
absolute `ANOVA_DATA_DIR` overrides that location for an installed build.
Portable builds keep their profile in `Data` beside the executable.

* `recovery.json` v1 keeps at most 12 active or unresolved actions with
  up to three path fields each. It has an 8 MiB read and publication limit.
  A full log requires review before another managed mutation. An unreadable,
  externally changed, malformed or future ledger is preserved. Close the
  app and back up the complete profile before repairing it. Preserve a
  damaged ledger separately if a new ledger is required. Never discard a
  record or stage to make an error disappear.
* `session.lock` lets only one instance save `session.json`. The writer
  acquires the lock before loading the layout and holds it through its
  final save. If the lock is unavailable, a second window can restore a
  readable layout. A read-only warning means changes in that instance
  will be lost on exit. Close the writer, check profile permissions and
  restart to enable saving. A lock file remaining after exit is normal.
* `recovery.lock` is an exclusive file handle held by the writer. Its
  existence after exit is normal. If another instance owns the profile,
  close it, then restart. Check profile permissions and free space if a
  failure persists. A denied or failed start record stops the mutation.
  A failed completion update can leave an actionable warning.
* `tasks.json` v1 stores up to 32 recent summaries without file paths.
  A legacy interrupted operation may have only this summary. The index and
  read-only tools use their own restart behavior. For a malformed task
  file up to 32 KiB, back up the profile before using **Clear history**.
  An unreadable or larger file requires inspection with the app closed.
* Profile records are local, unencrypted and subject to the profile ACL.
  The app never saves archive passwords in these records. The session,
  task and recovery writers compare the last observed bytes before each
  replacement attempt and refuse a changed file. Use a trusted profile.
  A hostile same-user process can race a path-based check.

## Scope and validation

Operation markers cover the native application queue and the mutating
advanced tool workers. They do not capture independent Shell extension
side effects or reconstruct an entire multi-file transaction. The profile
contains only unresolved or active records. It does not retain a permanent
per-file audit trail. Work already committed can remain after cancellation.
Live workers clean up through their own handles or exclusive temporary
objects. Startup never removes a file on the basis of its name.

[Windows recovery evidence](validation/m10/recovery.txt) includes forced
process termination, interrupted review, denied and disk-full publication,
locked files, changed destinations and rollback conflicts. Forced process
termination does not simulate physical power loss, controller write-cache
loss or an unplugged storage device.
