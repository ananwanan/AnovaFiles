# M8 archive acceptance | in progress

M7.4 remains deferred by maintainer decision. Base 52efb1a is the
[M7.6 delivery](https://github.com/ananwanan/AnovaFiles/actions/runs/50322301119).
See the [plan](M8.md). No archive action is exposed in the desktop app.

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
