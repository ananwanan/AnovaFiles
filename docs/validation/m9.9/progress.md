# Phase A delivery checklist

- [x] Verify clean merge tree, Windows workflow and deferred acceptance.
- [x] Pin the embedded database and carry object identity on search hits.
- [x] M9.6 SQLite generations, watcher, search and native manager implemented.
- [x] Real NTFS baseline through 1,000,000 files, query parity and FTS5 probe.
- [x] Integrate trigram candidate lookup and verify schema migration.
- [x] FTS5 scale rerun, native manager and indexed ZIP navigation.
- [x] Live Windows watcher convergence for both ZIP and 7z extraction.
- [x] Index and 7z creation, search, cross-volume move, Shell recycle, cancel and restart coverage.
- [x] M9.7 owned message routing, native fixture, desktop menu controls at all four scales and provider inventory.
- [x] Identify transient ALPC port growth and measure the 180-second idle interval.
- [x] Verify a genuine independently distributed owner-drawn provider. [ContextMenuMaster v0.7](../../milestones/M9.7-REPORT.md#real-third-party-verification) passed 256 native cycles.
- [x] M9.8 independent 18-input reference matrix, integration and >4 GiB verification.
- [x] Verify real 7z disk exhaustion, correct read-only conflict handling and repeat the matrix.
- [x] Run wrong-key retry and opposite-pane extraction in dark and light profiles.
- [x] Verify real index and extraction interruptions and closure of the originating tab.
- [x] Run all six mandatory local commands on ae9f99b.
- [x] Windows push 51090142751 passed on be3b82d. This predates the read-only fix.
- [x] Include the exact-delivery hosted check in hosted.ps1. Run after publication and retain the result with the delivery record.
- [x] Repeat all six local checks on 8a81026 and the [desktop and integration cases](retest.txt).
- [x] Compare 100,000 files in [three alternating Release pairs](paired.txt) with the same result fingerprint.
- [x] Verify the mandatory local [exit criteria](../../milestones/M9.9.md).

**Final mandatory hosted gate** — M9 is COMPLETE only when
`& ./docs/validation/m9.9/hosted.ps1` returns PASS for the exact delivered
commit. Keep its SHA and Actions URL with the delivery record.

Do not open M10 while any mandatory item is unresolved.
