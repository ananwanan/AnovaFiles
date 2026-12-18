# M8 archive acceptance | accepted for the documented Windows ZIP subset

## Merge verification

Base 52c1aed has the same Git tree as e20ee89. PASS
[delivery Windows CI](https://github.com/ananwanan/AnovaFiles/actions/runs/50349737738).
PASS [PR checks](https://github.com/ananwanan/AnovaFiles/actions/runs/50375370033)
and [main Windows CI](https://github.com/ananwanan/AnovaFiles/actions/runs/50375760889).
These runs predate the local validation changes below.

* PASS all six commands in docs/validation/m7/checks.ps1 with the new
  tests on Windows x64 MSVC, Rust 1.100.0. 76 passed, 0 failed, 21 ignored
  including the new disposable-volume trial. No release code changed.
* PASS native Release scroll and OLE drop at 96, 144 and 192 DPI in
  addition to the earlier 120 DPI results. Set M8_DPI to the window DPI
  and run desktop.py with M8_TRIAL=scroll and then drop. Inspect the
  three captures for sample.zip, hello.txt and sample.zip selected again
  after switching tabs twice and returning. The script samples dark-theme
  selection pixels. Each ZIP refused the drop and each physical folder
  accepted Copy. Restored 192 DPI. The right edge of the resized window
  extended off the 2048 by 1536 desktop at 192 DPI.
* PASS 192 DPI smoke and compete again. Sampled peak private bytes
  215601152 and 222683136 respectively. During 256 MiB extraction,
  copy, search and preview requests saw 63, 154 and 207 stages.
  Quick Look displayed the matched text and the copied bytes matched.
* PASS deterministic publication race. After sync a competing creator
  acquired the destination before rename. Its bytes and the external
  sentinel survived, with no stage left. The pinned parent test also
  passed. Exhaustive junction races remain NOT RUN. ETW remains BLOCKED
  as described below. M8 requires containment and responsiveness evidence
  without prescribing exhaustive scheduling or a specific tracing tool.

### M8.2 disk exhaustion

M8.2 explicitly requires exercising disk exhaustion. PASS injected
ERROR_DISK_FULL at sync for both operations. PASS real exhaustion on the maintainer-provided T: NTFS volume
(103804928 bytes). A temporary 60 MiB reservation left 26689536 bytes
free. Both creation and extraction failed with OS error 112 and passed
all integrity and cleanup assertions. After removing the reservation,
zip_round_trip_and_refusal passed with TEMP and TMP on T:. Only System
Volume Information remained. This supersedes earlier NOT RUN entries.

Mount an isolated, uncompressed disposable NTFS volume with 20 to 28 MiB
free and keep TEMP on a different drive. In PowerShell, substitute its
drive root below. The test copies a 16 MiB Store archive or payload into
a fresh directory for each operation. Require OS error 112, unchanged
input and external sentinel, no reported output and no staging residue.

```powershell
$env:M8_DISPOSABLE_VOLUME = 'X:\'
cargo test -p anova-fs --locked --test operations zip_real_disk_full -- --ignored --exact
```

DEFERRED BY MAINTAINER to M10: per-frame ETW (BLOCKED by trace
permissions) and exhaustive hostile filesystem races (NOT RUN).
Sampled latency cannot establish frame pacing and deterministic races
cannot exclude every interleaving. See Interaction probes for reproduction.

M7.4 remains deferred by maintainer decision. Base 52efb1a is the
[M7.6 delivery](https://github.com/ananwanan/AnovaFiles/actions/runs/50322301119).
See the [plan](M8.md) and [current delivery matrix](#delivery-validation).
The probe and M8.1 sections below describe earlier builds.

## M8.0 directory probe

The [Rust probe](../../crates/anova-fs/src/archive.rs) reads classic ZIP
metadata using [PKWARE APPNOTE](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT)
sections 4.3.12 and 4.3.16. It retains raw bytes and snapshot-relative
ordinals. The tail scan reads at most 65,557 bytes. Before allocating the
directory and row vector, cap them at 8 MiB and 32,768 entries respectively.
Raw names are copied separately, totaling at most the directory size,
with 4,096 bytes and 128 slash-separated components per name (including
empty components). Cancellation is cooperative before opening the scan,
between 64 KiB directory chunks and per row. A blocked read can delay it.

This deliberately narrow prototype trusts no member as a disk path.
It does not verify local headers, compressed payloads, CRC, source
identity or extraction safety. Reject ambiguous end records, classic
ZIP64 sentinel values, multipart indicators and encrypted member flags.
Unsupported variants are outside the tested subset.

| Format | Directory | Payload read | Write | Cancellation | Integrity |
| --- | --- | --- | --- | --- | --- |
| Classic ZIP | PASS fixture subset | NOT RUN | NOT RUN | PASS probe only | NOT RUN |
| TAR | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN |
| 7z | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN |
| RAR | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN |

### Backend decision still open

* The locked transitive async_zip 0.0.17 (MIT) uses a count-based
  Vec::with_capacity in src/base/read/mod.rs before per-entry decoding.
  A direct call alone does not enforce our directory budget. No direct
  dependency added. Verify reader limits and duplicate semantics before
  selecting a codec.
* The local AnAnArchiver C++ reader depends on project-specific password,
  path, Unicode and safe-output code. Reuse the test scenarios first.
  No code copied. A native libarchive adapter needs a separate build,
  [license review](https://github.com/libarchive/libarchive/blob/master/COPYING)
  including linked codecs, and clean Windows x64 deployment tests.
* NOT RUN for upstream advisory review against a final version, native
  packaging and clean-machine loading. Select candidates and test
  bounded reads, CRC failures, interruption and round trips before
  committing dependencies. No backend approved for extraction.

### Reproduction

Run cargo test -p anova-fs --locked --test archive. The checked-in
[fixture generator](../validation/m8/fixture.py) uses Python zipfile.
The duplicate-name warning is expected. The Rust tests require no Python.
They cover duplicate paths, Unicode, a directory, a comment, empty ZIP,
every truncated prefix, invalid record fields, encryption, multipart,
count limits, ZIP64 markers and cancellation. The initial test build
failed with E0382. Borrowing the mutation buffer fixed it.

M8.1 through M8.3 remain open. Next bind ordinals to source snapshots
and test implicit directories, replacement and bounded worker delivery
before adding read-only navigation. Follow the desktop matrix in M8.md
once archive UI exists.

### Local Windows x64 validation

PASS all six commands in docs/validation/m7/checks.ps1, 64 tests passed,
19 ignored. PASS all three archive tests again with --release. PASS
120 DPI Release search, Locate and Quick Look smoke using the M7.6
interaction trial. The selected needle.txt preview showed North.
NOT RUN archive GUI (no commands exposed yet) and hosted M8 CI.

## File view regression

PASS on Windows Release. Switch from Details to Grid in a populated folder. The first icon row replaces the column headings without a blank strip. Switch back to Details and verify that Name, Date modified, Type and Size return.

## M8.1 local browser

Windows x64 MSVC, Rust 1.100.0, local changes over db49225.
PASS all six locked workspace checks in docs/validation/m7/checks.ps1
(70 passed, 20 ignored). A running GUI previously prevented replacement
of the executable with OS error 5. Closing that trial and rebuilding
passed. Cargo still flags proc-macro-error2 for future incompatibility.

| Capability | Scope |
| --- | --- |
| Browse, sort, select | Classic ZIP central directory, Details and Grid |
| Read payload, preview, launch, nested ZIP, drag out | Disabled |
| Mutations, extraction, creation | Disabled |
| Encryption, multipart, ZIP64 markers | Rejected by probe |

Limits per snapshot are 32,768 records, 8 MiB directory, 4096 bytes per
name, 128 split components including trailing empties, 65,536 nodes
including root and two child orderings. Display labels are bounded by
the raw name budget with hex expansion for undecodable or unsafe text.
Absolute, colon, backslash, dot, parent and empty interior components
reject the catalog. Legacy bytes that happen to be UTF-8 may be ambiguous.
DOS timestamps are local, with no timezone guarantee.

The lockfile adds one direct edge to the already resolved same-file
1.0.6 (MIT or Unlicense, BurntSushi/same-file, Windows via winapi-util).
This reuses its safe file identity API without new packages. Windows
replacement tests passed. Upstream maintenance cadence was not assessed.

### Release scale trial

PASS python docs/validation/m8/scale.py from the repository root.
Single run on freshly generated empty files in 100 folders, cache
uncontrolled. Open includes validation. Reindex is a separate second
build. Cancellation measures return after the 50th cooperative poll
requests cancellation. Lookup is an aggregate of 10,000 child accesses.

| Entries | Open ms | Reindex ms | Lookup us | Cancel us |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 0.394 | 0.051 | 8.4 | 12.9 |
| 1000 | 0.592 | 0.205 | 8.4 | 28.5 |
| 10000 | 3.190 | 2.000 | 8.3 | 115.7 |
| 30000 | 8.716 | 5.382 | 8.3 | 113.4 |
| 32768 | 9.906 | 6.840 | 8.5 | 103.3 |
| 32769 | rejected 0.230 | — | — | — |

### Native interaction and remaining gates

PASS 120 DPI Release with catalog.zip alone in a temporary directory.
Down, Enter, Enter showed both same.txt rows. Ctrl+A highlighted both.
Backspace twice restored the selected ZIP. Alt+Right reentered it.
Click Grid and check a, empty and the Unicode folder. Ctrl+T and Ctrl+Tab
preserved Grid. Rename the source and copy the original back under the
same name. The changed-source message appeared and F5 reloaded the root.
Peak process private bytes sampled every 50 ms were 143,613,952 during
this small trial. Initial Grid labels rendered as ellipses and passed
after correcting label layout.

NOT RUN at 96, 144 and 192 DPI. Repeat the sequence at each Windows
scale. Also double-click a ZIP below the fold, test scroll restoration
after switching tabs, try forbidden shortcuts and drag targets, and
exercise search, Quick Look and transfers in another tab during scans.
NOT RUN large-catalog first paint, frame times, peak memory by size,
UI cancellation and queue saturation during shutdown. Retain the scale
fixtures, open in several tabs, repeatedly refresh, cancel and close
while sampling private bytes, frame intervals and input-to-paint latency.
NOT RUN hosted Windows CI. Run the branch workflow before acceptance.

Open limitations include physical-only session restore, one retained ZIP
branch per pane, return to search results for search hits, root reset
on refresh, and metadata polling gaps described in ARCHITECTURE.md.
The following section records subsequent write-path and desktop validation.

## Delivery validation

Windows x64 MSVC, i5-12600KF, 32 GB installed, RTX 4060 Ti. Source
7d0bda8 includes ZIP tree extraction from 1c31e60 and the final scroll
correction. PASS six local locked checks including Release. 76 passed,
20 ignored. See [checks](../validation/m8/checks.txt). The future
compatibility warning for proc-macro-error2 remains.
[Hosted Windows checks](https://github.com/ananwanan/AnovaFiles/actions?query=branch%3Afeat%2Fm8)
must be green on the delivery commit. Local results do not attest to CI.

| Format | List | Read and verify | Create | Cancellation |
| --- | --- | --- | --- | --- |
| Classic ZIP | PASS metadata subset | PASS Store and raw Deflate | PASS Store | PASS |
| TAR, 7z, RAR | NOT RUN | NOT RUN | NOT RUN | NOT RUN |

Selected the Rust ZIP path. The lockfile adds direct edges only. The
published package manifests for flate2 1.1.11, crc32fast 1.5.6 and
windows-sys 0.61.2 offer MIT or Apache-2.0. The existing Rust backend
uses miniz_oxide 0.8.9. No bundled native archive DLL or command-line
fallback. The [RustSec tree](https://github.com/RustSec/advisory-db/tree/d1dd20eee77ca1ca60ed63d7bc9c0d1db691e284/crates)
had no crate directories for these four packages or same-file at review.
This lookup does not audit the workspace or guarantee future support.
Clean-machine native codec deployment is outside this backend. The
libarchive and AnAnArchiver alternatives remain deferred. No maintenance
commitment was inferred from package availability.

### Limits and containment

Use drive paths with Unicode components. ZIP reads for extraction require
1–256 contiguous entries in local record order, ASCII or flagged UTF-8,
no extra fields, descriptors, encryption or ZIP64. The member path limit
is 1024 UTF-16 units, 255 per component, 32 components, at most 256
created subdirectories. Each file has a 64 MiB compressed and expanded
limit, 100:1 expansion limit and the job has a 256 MiB expanded limit.
Directories must expand to zero bytes. Nested archives remain ordinary
files. Creation uses an explicit list of regular files from one folder.
No directory traversal, metadata restoration or recursive inclusion of
output. Link inputs are refused. Cancel or retry through a fresh submission.
See [handle lifetime and publication](../ARCHITECTURE.md#m8-zip-writes)
and [Windows rename semantics](https://learn.microsoft.com/windows-hardware/drivers/ddi/ntifs/ns-ntifs-_file_rename_information).

* PASS headless tests under anova-fs. Run cargo test -p anova-fs --locked.
  The [tree fixtures](../validation/m8/trees.py) cover explicit, implicit
  and empty directories, alias and file/folder conflicts, traversal,
  mixed separators and depth. Other tests exercise reserved names, ADS,
  UNC, malformed lengths, wrong CRC, truncated Deflate, reparse and
  symlink attributes, lock contention, exclusive creation, cancellation,
  source write denial and retry. A rename attempt on the pinned directory
  failed. External sentinel assertions are included in the tree, stream,
  native handle, fault and desktop trials.
* PASS simulated ERROR_DISK_FULL at the synchronization boundary on both
  paths. Only job-created output was cleaned. NOT RUN real full volume.
  This desktop lacks administrator rights for a disposable VHD. Repeat
  on an isolated low-space volume with free space below expanded size.
* PASS denied creation on a temporary folder with an explicit deny ACE.
  PASS cooperative cancellation during extraction of 256 stored 1 MiB
  files. After detecting five stages, Alt+X to removal took 3.50 ms in
  one trial with Tasks open. An initial trial without Tasks open did not
  cancel. Forced process termination during staging left five temporary
  files and no published files. There is no automatic orphan deletion.
  Existing output blocks retry until the user inspects it. A later failure
  during publication can leave a subset of the output.

### Desktop and timing evidence

Run python docs/validation/m8/desktop.py on an unlocked Windows desktop
after a Release build, with Pillow and psutil installed. It generates a
temporary session, drives the foreground test window and saves client
captures. Repeat with M8_DPI set to the expected DPI at each scale.
The test window was resized at 192 DPI. Restore the original display scale
after testing. PASS all rows for Enter, root return, Ctrl+Alt+E and
Ctrl+Alt+Z. Python verified the extracted nine bytes and read back the
new ZIP member byte-for-byte. The first test used End and selected the
output folder. Down correctly selected the archive.

| DPI | Scale | Peak private bytes sampled every 50 ms |
| ---: | ---: | ---: |
| 96 | 100% | 135847936 |
| 120 | 125% | 147484672 |
| 144 | 150% | 164683776 |
| 192 | 200% | 232120320 |

At 120 DPI repeat with M8_TRIAL set separately to scroll, large,
compete, denied, cancel and interrupt. The interrupt trial kills only
the child test process. See [captures and fixtures](../validation/m8/).
PASS below-fold double-click, switch tabs twice and return. The last
selected ZIP was initially clipped because suspension rounded a fractional
first row down. Rounding up for ZIP suspension restored the selected row.
PASS five-tab large catalog trial including blocked mutation shortcuts,
refresh, Escape and shutdown. The first capture completed at 512 ms,
including a deliberate 400 ms delay. Peak sampled private memory was
219062272 bytes. PASS cross-pane copy submission, search and Quick Look
during 256 MiB extraction. The trial observed 54, 140 and 182 pending
stage files respectively. The M5 queue serialized the copy. Both the
copied text and the 256 extracted files were checked for presence.
The text copy was compared byte-for-byte.

PASS python docs/validation/m8/scale.py. At 32768 records the first
indexing progress callback arrived at 3.067 ms. The single complete
catalog was ready at 10.195 ms. Cancellation took 118.2 microseconds
after the trigger. 32769 entries were rejected in 0.302 ms. See the
[raw timings](../validation/m8/scale.txt). Single local runs with
uncontrolled cache. These are worker times, not frame times.

### Multi-scale stress

PASS on the final Release executable. Repeat large and compete at each
scale. The stage counts were sampled at copy, search and preview requests.
Peak private bytes were sampled at 50 ms intervals.

| DPI | Five-tab large peak | Competing tasks peak | Stage counts |
| ---: | ---: | ---: | --- |
| 96 | 221700096 | 141983744 | 62 / 145 / 194 |
| 120 | 219062272 | 148557824 | 54 / 140 / 182 |
| 144 | 237948928 | 169467904 | 50 / 118 / 163 |
| 192 | 267771904 | 239714304 | 58 / 141 / 183 |

### Interaction probes

PASS at 120 DPI with M8_TRIAL=drop. The separate STA WinForms
[source](../validation/m8/source.ps1) offered one real file via OLE.
The ZIP returned None and left the parent unchanged. After Backspace,
the same drop returned Copy and the file contents matched. See the
[paired result](../validation/m8/drop.txt). Earlier synthetic attempts
timed out or failed the positive control. Only the activated source
window with a real drag gesture counts. Use an unobstructed 2560×1440
desktop. The script moves the pointer between temporary test windows.

PASS sampled interaction with M8_TRIAL=latency at 120 DPI on the same
desktop. GetPixel on the screen DC detected the first highlighted row
33.05 ms after Enter on the 32768-file archive. Alternating Down and Up
40 times with 60 ms between samples gave 11.40 ms median, 17.01 ms
nearest-rank P95 and 18.29 ms maximum from key injection to the observed
color change. See [samples](../validation/m8/latency.txt). Single run,
dark theme, fixed coordinates, including polling overhead.

BLOCKED per-frame ETW tracing. PresentMon 1.8.0 reported access denied
when starting the trace session. Repeat the large trial with an authorized
Performance Log Users account and capture anova-app.exe. NOT RUN exhaustive
hostile filesystem races. Stress junction replacement during publication on
a disposable volume. The pinned-directory test covers a rename attempt.
These limits apply to Windows x64 only.
