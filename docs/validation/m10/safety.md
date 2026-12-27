# M10.4 — File operation safety on Windows x64

2026-12-27, Windows 11 Pro build 26300, NTFS, Rust 1.100.0 MSVC,
locked release profile. The worker changes under review are in 9962f1c,
3c935de, 05a0302, b57227d, 3166f4d, aa469ad and 02cd08d. Other M10 work continued in this checkout.
For interruption and restart checks see [Recovery](../../RECOVERY.md).

## Native archive publication — PASS

The M8 ZIP follow-up and the equivalent 7z, RAR4 and RAR5 tests ran in
70.15 s excluding the build. Both Rust tests passed. Each campaign
created a fresh input and destination in a test tree, a spare
junction and a separate target outside the tree with one sentinel. No junction pointed at pre-existing data.

| Route | Checked payload | Directory levels | Successful publications | Refused swap attempts | Junction refusals |
|---|---|---:|---:|---:|---:|
| ZIP shortcut | dir/sub/hello.txt | 4 | 128 | 976 | 2 |
| ZIP archive browser | dir/sub/hello.txt | 4 | 128 | 5,350 | 6 |
| 7z archive browser | dir/sub/hello.txt | 4 | 128 | 3,169 | 6 |
| RAR4 archive browser | testdir/test.txt | 3 | 96 | 4,328 | 5 |
| RAR5 archive browser | helloworld.txt | 2 | 64 | 131 | 4 |
| **Total** | | **17** | **544** | **13,954** | **23** |

- Each level from the file's parent through the destination's parent
  ran 32 times. After flushing all staged payloads and before publication, a
  second thread had to attempt a directory rename and receive Windows
  error 5 or 32. Only then could the worker advance. The thread retried
  through handle release, moved the directory aside and put a real
  junction in its place. Each trial had to achieve that swap within the
  timeout. The number of retries depends on scheduling.
- After restoring the directory, each run checked the extracted bytes,
  unchanged archive bytes, absence of stage names in the output root,
  and the exact content and entry count of the outside directory.
- Separate negative tests installed a junction ahead of extraction at
  the final leaf, every intermediate directory, the output root and
  its parent, then tested another at the leaf after the staging flushes.
  The shortcut creates an exclusive new output root beside its source,
  so its two refusal cases were an occupied root and a late leaf.
  No checked payload was published through a junction.
- Twelve additional cases covered three changes on each of the four
  browser routes. A byte-identical copy replaced the catalogued source,
  a file appeared at an initially vacant name, or an equal-length
  competitor replaced an existing target after staging. All failed
  before conflict approval or publication. Both the competitor and the
  parked original survived the last case.

The [driver](archive_races.py) decodes the two public libarchive test
fixtures from a local source checkout and verifies their SHA-256 values.
The reference revision was
`03036ffa409a2aa1c5bbad35be2202641a040fda`. ZIP uses the committed M8
tree and the test builds a real nested 7z file. To repeat on an NTFS
host with Cargo, Python and directory junction support, run from the
AnovaFiles root with `LIBARCHIVE_SOURCE` pointing to the libarchive
checkout.

```powershell
python -X utf8 -B docs/validation/m10/archive_races.py $env:LIBARCHIVE_SOURCE --rounds 32
```

The default Windows suite also runs a one-round ZIP and 7z matrix.
See the [test implementation](../../../crates/anova-fs/src/operations/zip_job/safety.rs).

## Other mutations

The initial workspace run failed `retry_requires_original_file`. An
unavailable destination returned before the source identity could be
saved for an explicit retry. In 3166f4d the worker freezes the lookup
result once and reports an unavailable destination per root, after
capturing retry information for eligible copies. The original assertion
and a new file-plus-directory Copy and Cut regression passed. Debug
`cargo test -p anova-fs --locked --test operations` passed all 25 default
tests with ten optional workloads filtered by their ignore markers.

After 02cd08d, the debug archive integration suite passed ten tests
with three opt-ins. The focused `operations::zip_job::create::` test
also passed. It checks an identical replacement of an advanced archive
creation input with restored modification time and a different ID. It
also checks that a second creator cannot reuse the staging name, a
live directory cannot be swapped, a foreign file prevents removal and
an emptied directory can be discarded by handle. No commercial RAR
encoder was invoked. `cargo clippy -p anova-fs --all-targets --locked
-- -D warnings` passed.

| Area | Safety property and representative checks |
|---|---|
| Name validation | Single-component checks reject traversal, absolute names, reserved devices including superscript digits, stream syntax, trailing dots and spaces. Native case collisions, case-only rename, Unicode and paths beyond 260 characters are exercised by `create_and_rename` and the batch suite. |
| Create, copy, rename and permanent removal | Parent chains use non-following directory handles. Creation is exclusive. Replacements use a verified old handle and refuse a competing name. A changed leaf cannot retarget a rename or permanent removal. `tree_and_move` refuses recursion into the source. Lock, read-only and denied-access cases keep the originals. |
| Conflict decisions | Replacing the destination directory during the first conflict stops both copies. An edit of the same length with restored last-write time still fails the change-time check. Batch undo refuses a changed parent or source. Archives check destination identity before decoding and again at publication. |
| Move cleanup | The worker compares data through both handles before removing a copied source. Equal lengths with different bytes, a replaced destination and late merge collisions retain the source. Postorder directory removal still matches the directory ID. |
| Cancel, publication and rollback | Exclusive stages are discarded by handle. Injected error 112 exercises sync and publication failure. A vacated name receives the original back. If another file appears, both it and the original backup remain, with an error and recovery path. Completed earlier members can remain after a later failure. |
| Index and clipboard | Checked search snapshots are revalidated at execution, including a later move after an earlier conflict. A clipboard sequence change invalidates the associated in-process snapshot. The worker never treats an index hit as authority to bypass live checks. |
| Duplicate cleanup and report export | Independent file IDs, hard-link counts, full-byte comparison, forced digest collision, changed keeper and marked-group checks. Selection helpers retain a keeper. Scanning alone deletes nothing. A stale report replacement approval cannot authorize a changed file. [Recovery trials](recovery.txt) include a real Shell recycle of a disposable duplicate through an exclusive pinned staging directory. |
| Recycle and links | Junctions and symbolic links in selected trees cause refusal. Recycle requests use the Shell with no permanent-delete fallback. Permanent removal uses its own confirmation path. The Shell exercises use disposable objects and leave the Recycle Bin under user control. |

### Release results

PASS for all nine focused library checks. The five integration
executables passed all 62 default tests. Twenty opt-ins were initially
skipped by the default invocation. The counts below show the default
run separately from the explicit Windows checks.

| Executable | Passed by default | Default seconds | Further Windows tests |
|---|---:|---:|---:|
| archive_formats | 10 | 0.53 | — |
| batch | 6 | 0.13 | — |
| index_workflows | 4 | 2.53 | 1 passed in 0.74 s |
| operations | 25 | 0.20 | 7 passed in 29.61 s |
| tools | 17 | 2.67 | 2 passed in 0.31 s |

All ten selected opt-ins passed. The other ten opt-ins are outside
this focused run. The second-volume test parent was empty afterwards.
The Shell tests recycled a test file, a nonempty directory and an
indexed file moved between the two drives. The index followed the
move and removal. The NTFS tests covered live replacement, symlinks,
junctions, a denied folder, a sparse 4,294,967,297-byte file and a
compressed hard-linked file with a 65,536-byte allocation.

Individual observations under concurrent load included 14.1667 ms
from cancelling a paused copy to completion, a 2 GiB copy with a slow
consumer in 19.9934 s and the latest of 500 previews in 125.1123 ms
during a copy. A separate thumbnail and transfer finished in 148.5151 ms
during an active checksum job. These are single runs.

### Reproduce the worker checks

Set `ANOVA_SECOND_VOLUME` to a disposable empty test parent on a second
local NTFS drive. The recorded trial used C: for temporary directories
and D: for the other parent. Use a Windows desktop session with Shell,
symlink permission and room for the large-file fixtures.

```powershell
cargo test -p anova-fs --locked --lib -- operations::zip_job::create::
cargo test -p anova-fs --release --locked --lib -- operations::mutation:: operations::batch::tests::staged_failures operations::tools::safety_tests operations::zip_job::staging_failure operations::native::pinned_directory
cargo test -p anova-fs --release --locked --test operations --test archive_formats --test batch --test index_workflows --test tools --no-fail-fast
cargo test -p anova-fs --release --locked --test operations -- --ignored --exact --test-threads=1 cross_volume recycle symbolic cancel_large large_slow_receiver preview_during_large_copy transfer_and_thumbnail_during_checksum --nocapture
cargo test -p anova-fs --release --locked --test tools -- --ignored --exact --test-threads=1 links_and_live_replacement ntfs_storage_matrix --nocapture
cargo test -p anova-fs --release --locked --test index_workflows -- --ignored --exact cross_volume_and_shell_recycle_converge --nocapture
```

## NTFS named streams — PASS

A follow-up review identified a data-loss case outside the original
colon-name refusal. An ordinary NTFS file or directory can own extra
data streams. Copying only the default bytes and deleting the original
would discard that data. The worker now queries
[stream information](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/ns-ntifs-_file_stream_information)
through the checked handle. It refuses copy-based transfers when a
source has a named stream or stream inspection is inconclusive. It also
checks immediately before deferred source removal. Native same-volume
moves into a free name preserve the original object and its streams.

Duplicate grouping skips candidates with named streams. Approval checks
both keeper and target again. The staged target is checked before the
Shell handoff. Ordinary checksums continue to describe the default
stream. Explicit replacement of an old destination still replaces that
file. Archive creation does not preserve named streams.

Four focused debug tests passed on real NTFS files and directories.
The first duplicate fixture used a one-letter base name that Windows
parsed as a drive prefix and refused with error 5. The corrected test
uses a longer leaf under the temporary directory. The tests checked
same-volume rename, ordinary copy, replacement, nested directory
preflight, C: to D: moves, deferred deletion with matching default
bytes and stamps, duplicate grouping, single-item review and marked
cleanup preflight. Stream bytes survived all refusals. The serial debug
regression run passed eight focused library checks, 26 default operation
tests, 18 default tool tests and both explicit cross-volume cases.
These checks followed the earlier release measurements above.

Set the second volume as described above and run the focused checks.

```powershell
$env:CARGO_BUILD_JOBS = '2'
cargo test -p anova-fs --locked --lib --test operations --test tools -- named_streams --include-ignored --test-threads=1
cargo clippy --locked -p anova-fs --lib --test operations --test tools -- -D warnings
```

## Boundaries

This matrix covers every directory level of these fixtures and the
specified schedules. It cannot prove all possible interleavings.
The local native path requires supported Windows drive-letter names.
Network providers, other file systems, privileged changes, malicious
same-user code and writes through existing mapped views are outside
these results. The Shell resolves path-based items and needs delete
sharing. Another writer can still race the Shell after validation.
Clipboard data from another program has no AnovaFiles search snapshot.
There is no whole-tree atomicity guarantee. The injected disk-full
cases do not measure a genuinely exhausted volume or hardware power
loss. No unrelated files or existing Recycle Bin entries were used as
fixtures.
