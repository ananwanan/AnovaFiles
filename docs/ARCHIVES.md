# Archive workflows on Windows

Select a ZIP, 7z or RAR in a physical folder or in search results. Press
Enter or double-click. For a different suffix use **Ctrl+Alt+A** and
**Open as archive** on one file. Filename associations only choose a route.
The reader checks the archive structure. For a split archive, start with
the first part and keep all parts together. The missing-volume dialog
lets you locate the first part and retry.

Use Enter on a directory, Backspace or Alt+Up to go up, Alt+Left/Right
for history and F5 to reload. The virtual list has sorting, filtering,
multi-selection, Properties and Copy path. Solid blocks need not have
individual packed sizes. Missing metadata stays unknown. Browser state
belongs to the open view. Session restore returns to physical folders.
Changes detected in the source invalidate the listing. Reload before retrying.

* **Space** requests a verified member of at most 2 MiB for the existing
  preview UI. The bytes stay in memory. This never launches a file.
  Solid archives may require reading preceding members.
* **Test archive** streams data through the reader and reports verified,
  failed, unsupported, skipped and unchecked counts in Tasks. It can
  stop at the first error. A listing alone says nothing about integrity.
* **Extract all** or **Extract selected** preserves relative paths and
  includes descendants of selected directories. Use the suggested
  .extracted folder, enter a destination, choose a folder, extract here
  or target the other physical pane. Review conflicts in **Ctrl+J**.
  Skip, keep both, explicitly replace, or cancel. Earlier published
  outputs can remain after an interruption.
* In a physical folder select sibling files or folders and press
  **Ctrl+Alt+A**. Choose an output outside the sources. For 7z choose
  Store or LZMA2 level 1–9, solid mode, optional password and name
  encryption, and optionally an integer split size in MiB. Allow room
  for staging and volume copies. Existing split parts block publication.
  The classic ZIP shortcuts **Ctrl+Alt+Z** and **Ctrl+Alt+E** remain.
* Unlock applies to the current archive view and jobs using that view.
  Cancel closes the prompt. Retry a rejected password or recheck the
  source if corruption is possible. Some encrypted headers cannot
  distinguish a damaged stream from an incorrect key. Passwords are
  excluded from persisted settings, command lines and task history.
  There is no guarantee of process-memory zeroization.

## Tested capabilities

These results apply to [tested fixtures](milestones/M9.8-REPORT.md).
A reader may reject other methods, flags, sizes or layouts. Shared task
controls are cooperative at I/O and codec output boundaries. A blocking
read, key derivation or a solid block can delay cancellation.

| Operation | ZIP | 7z | RAR4 | RAR5 |
| --- | --- | --- | --- | --- |
| Detection and listing | Classic directory | Signature and decoder | Signature and decoder | Signature and decoder |
| Streaming, full and selected extraction | Store, Deflate subset | Yes | Yes | Yes |
| Creation | Store, regular files | Store, LZMA2, files and folders | No bundled encoder | No bundled encoder |
| Solid data | No | Read and write | Read | Read |
| Encrypted data and headers | No | Read and write | Read | Read |
| Multipart | No | .7z.001 and up, read and write | .part1, .part001, .rar/.r00 read | .part01 read |
| Integrity test | Length and CRC | Reader checks and length | Reader checks and length | Reader checks and length |
| Progress | Task and bytes | Task and bytes | Task and bytes | Task and bytes |
| Cancellation | M8 and shared task | Creation and extraction tested | Shared control, mid-solid timing NOT RUN | Shared control, mid-solid timing NOT RUN |
| Member preview | Bounded | Bounded | Bounded | Bounded |

## Implementation and limits

The file adapter selects a backend and retains volume identities. A
catalog owns ordinals, a virtual folder tree, sizes, optional packed size,
method, flags, timestamps and available integrity metadata. Reading and
verification run on workers. The decoder supplies bytes and ordinals.
Only the operation worker can create output files. It reopens inputs,
checks the original snapshot and plans the whole namespace before
writing. Duplicate or ambiguous names, traversal, rooted paths, device
names, invalid components, streams and unsupported links are rejected.
Existing ancestors and destination directories are pinned. Relative
native opens refuse reparse points. Untrusted display text never resolves
a destination.

Catalog limits include 32,768 entries and an 8 MiB directory/name budget.
Advanced formats have a 128 MiB decoder dictionary limit, 8 GiB per file,
16 GiB combined expanded size and at most 256 parts. Extraction limits
include 32 components, 4,096 files and 4,096 directory nodes. Creation
admits up to 4,096 inputs including descendants. Missing required lengths
are refused. Output lengths are enforced while reading. These limits do
not constitute a cap on total process memory or CPU time. The classic ZIP
write path retains its [M8 limits](milestones/M8-REPORT.md), including
256 members, 64 MiB per file, 256 MiB total and 100:1 expansion. ZIP64,
encrypted ZIP, descriptors, extra fields and split ZIP are outside that
extraction subset. TAR and editing inside an archive are unavailable.

Advanced extraction snapshots each output's presence, identity and
timestamps before decoding. It stages bytes in exclusive files, checks
streams and flushes before publication. A new or changed conflict target
stops the job, even with Replace all enabled. Recheck the destination
before retrying. Creation verifies decoded content against pinned source
handles. Before replacing a file the desktop worker records the backup
path, moves the verified old file by handle and publishes exclusively.
If another writer takes the final name, restoration cannot overwrite it.
On error inspect Tasks and preserve any reported backups or .anova-*.tmp
files. See the [recovery guide](RECOVERY.md) and the [ZIP, 7z and RAR
junction tests](validation/m10/safety.md). Do not delete residue based on a name
alone. There is no multi-file transaction or crash cleanup guarantee.
Use trusted inputs. The app does not propagate Internet zone information.

## Dependency and distribution decisions

The M8 ZIP implementation stays in place. The archive probe and
independent fixtures exercise sevenz-rust2 0.28.0 with Deflate enabled
and unrar-rs 0.16.14 with crypto-rust. These work in-process without
7-Zip, WinRAR, an SDK installation or a private native archive DLL.
A clean-machine distribution test remains outstanding. A native
libarchive build or 7-Zip component would add packaging and loading
work. The AnAnArchiver checkout at a2e4958 supplied a libarchive test
tree. No application code or GUI was copied. A top-level grant for that
reuse was not established.

Retain Apache-2.0 notices for sevenz-rust2. The unrar-rs package adds
an engine-specific restriction to Apache-2.0. Include the full
[unrar-rs license](licenses/unrar-rs.txt) in every binary distribution.
The decoder is never used to implement an encoder. No external RAR tool
is shipped. Complete the dependency notice audit before distribution.

Optional RAR creation requires a trusted, separately licensed Rar.exe.
Set **ANOVA_RAR_EXE** to its absolute local path before launch. The
worker checks and pins the named executable and parents. It uses separate
arguments, disabled external configuration and no shell or PATH search.
Only regular files, levels 0–5 and no passwords or splitting are accepted.
The installed tool determines the RAR version. A valid encoder was absent
in this environment, so successful external creation is **NOT RUN**.
