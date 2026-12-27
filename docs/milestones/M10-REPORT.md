# M10 acceptance record

**COMPLETE for the verified Windows x64 delivery under the
[owner decision of 2026-12-27](M10.md#owner-decision-2026-12-27).**
The 30-minute, two-hour and eight-hour gates pass by waiver. No completed
trial at any of those durations is claimed. The two five-minute workloads
passed independently. See the [checklist](../validation/m10/progress.md).

## Revision and environment

The final product and package inputs are from
`45d8c872d1377819fabc00ed614c378751d30831a29e9376a1ca90b18dbb250b`.
Later changes record the evidence and check the delivery. On a checkout
run `git rev-parse HEAD` and [hosted.ps1](../validation/m10/hosted.ps1)
to identify the exact delivery and require its own successful push jobs.
Earlier measurements below identify their candidates separately.

The M9 delivery 37401946ab82b1c9e8b7636c38f3fabdb5a9d8975b22cb18395d5521f575e810
passed [Windows](https://github.com/ananwanan/AnovaFiles/actions/runs/51940144211).
The tree-identical merge aa28571899c21115c58f609681c81c372342d1daeed2b6ad095308870ada1295
passed [Windows](https://github.com/ananwanan/AnovaFiles/actions/runs/51945624454).
Both were queried by full hash before starting M10. The [M9.9 matrix](M9.9-REPORT.md)
and the independent provider result close the M9.6–M9.9 Phase A gate.

The Windows 11 Pro x64 host ran build 26300 on an Intel Core i5-12600KF,
16 logical processors, 32 GiB RAM, local NTFS SSDs, 2560 × 1440 display,
120 DPI by default. Rust 1.100.0 MSVC, LLVM 23.1.5, VS 2026, Windows SDK
10.0.28000.0, 64-bit Python 3.14.7, psutil 7.2.2 and WiX 4.0.4 were used.
This shared machine was subject to background work and OS caches.

Rust 2024, GPUI 0.2.2 and gpui-component 0.5.1 remain in the presentation
and composition layers. Windows 0.61.3 bindings now cover private ETW,
UI Automation and system library loading. The app uses existing locked
packages for runtime diagnostics and embedded resources, including
rusqlite 0.44.0 with bundled SQLite 3.55.0, crc32fast 1.5.6 and
embed-resource 3.0.12. The archive readers use sevenz-rust2 0.28.0
and unrar-rs 0.16.14. No new external runtime installer is required.
See [architecture](../ARCHITECTURE.md) and [packaging](../PACKAGING.md).

## Measurement protocol

Use Release binaries with the locked Windows toolchain. Verify counts and
content before accepting performance results. For ordinary scrolling require
p95 under 33.3 ms in an active continuous scroll interval. Report stalls,
isolated cold starts and uncontrolled cache effects separately. Require
no stale publication or writes past a sentinel. Resource sampling must
cover warmup and repeated work, report high water and post-warmup trends
and investigate sustained increases. Any crash, integrity mismatch, orphan
or unresponsive five-second window probe fails a soak. Run the same
deterministic seed for 300, 1800, 7200 and 28800 second checkpoints.
A shorter run cannot certify a longer one. Keep all fixtures disposable.
The owner subsequently waived the three longer trials for this delivery.

## M10.1 — PASS, responsiveness

[Performance and reproduction](../PERFORMANCE.md) separates six synthetic
projection sizes, six physical flat folders, six indexed layouts and
[2,525 worker observations](../validation/m10/features.md). All 300 real
indexed queries agreed with recursive traversal. At one million files
the initial index took 288.44 s. Median exact and substring queries
took 15.584 and 3.517 ms versus 9,532.246 and 1,378.787 ms recursively.
An incremental add took 6.751 ms. Selecting half the synthetic million
fell from 444.6458 to 0.0009 ms using a shared order map.

In the [paired physical trial](../validation/m10/browse.txt), bounding early
projections brought the first completed paint from 16.76 to 1.76 s and
the maximum interval from 256.49 to 30.01 ms. P95 rose from 12.196 to
13.235 ms. One separate 10 s trace reported an impossible 56.93 s
interval. The four-run series was discarded. The new harness checks
clock consistency and event loss. Four [fresh ordinary runs](../validation/m10/paint.txt)
on 10,000 files yielded P95 of 11.613, 12.064, 11.814 and 12.217 ms.
The maximum observed interval was 18.69 ms. These are GPUI paint callbacks.

## M10.2 — PASS, lifetime and resources

The [ownership review](../PERFORMANCE.md) covers worker queues, watchers,
indexes, view retention, previews, archives, tasks and Shell objects.
The index event stream now closes after writer and watcher release.
Twelve immediate reopens passed. In [twelve desktop cycles](../validation/m10/desktop.txt)
the first and last private bytes were 210,448,384 and 213,057,536,
working set 151,052,288 and 153,182,208, handles 1,000 and 987,
threads 58 and 50, GDI 144 and 144, USER 74 and 76.
An 8,000 × 4,000 preview peaked at 130,699,264 private bytes and
dropped to 2,445,312. The 60 s idle run averaged 0.324% of this machine.

[Native samples](../validation/m10/native.txt) separate the pinned provider
from the installed Shell aggregate. The latter held 144 GDI and 57–58
USER objects through 64 menus. Process handles rose from 959 to 1,016.
In a separate 64-query probe they fell from 734 to 622 after 180 s idle.
ALPC ports fell from 83 to 12 by 175 s. These results show transient
retention and do not certify every installed handler or overnight behavior.

## M10.3 — PASS, interrupted operations

The [recovery guide](../RECOVERY.md) explains the versioned ledger,
explicit acknowledgement in Task Center, atomic profile updates and
manual treatment of retained stages. The session writer lease prevents a
second instance overwriting the first. A missing window cannot bypass
desktop write safeguards. [Fault injection](../validation/m10/recovery.txt)
includes process kills, conflicting writers, failed rollback, corrupt
storage, locked files, denied writes and disk-full errors. The initial
21 library cases passed in both profiles. A further 12-case Release
recheck includes competing instances and missing-window handling.

The [native restart trial](../validation/m10/native.txt) interrupted a scan
at 512 entries and recovered 6,001 files. Killing extraction preserved
one unpublished stage without replay. A separate tab close allowed a
256 MiB extraction to finish with the expected bytes.

## M10.4 — PASS, file integrity

The [safety matrix](../validation/m10/safety.md) records handle-bound
publication, live source and destination validation, rollback, keeper
verification and native Shell recycle behavior. ZIP, 7z and RAR4/5
sentinels survived 544 publications, 13,954 refused swap attempts,
23 junction refusals and 12 changed-identity checks. Both direct ZIP
and archive-browser paths were exercised. A late review found that
comparing only unnamed streams could authorize loss of NTFS data.
The fix refuses copy-based transfers and duplicate cleanup with named
streams. Native moves preserve the object. Four [Release checks](../validation/m10/local.txt)
passed, including file and directory streams across C: and D:.

## M10.5 — PASS, keyboard and accessibility

[Desktop evidence](../validation/m10/desktop.txt) includes 43 local screenshot
hashes for real light and dark windows at 96, 120, 144 and 192 DPI,
including compact, normal, maximized, modal and recovery layouts.
The matrix restored 120 DPI. Tests exercised navigation, focus restoration,
modal containment, password cancellation and session persistence.
The initial bare list announced no items. After the UIA change, Narrator
spoke the selected names, third of three and first of three. The
[read-only provider](../ACCESSIBILITY.md) exposes at most 17 file rows
around the cursor. Full assistive control of every widget remains outside
the measured result. The desktop reserved Ctrl+Alt+E and Ctrl+Alt+T.
Using toolbar actions and selected extraction passed the same file and
privacy assertions in both panes. The original shortcut paths remain.

## M10.6 — PASS under the owner's duration waiver

| Trial | Gate | Observation |
|---|---|---|
| Desktop, seed 102027 | PASS | 300.211 s, 1,085 actions, hashes, session and cleanup verified |
| Concurrent I/O, seed 2701226 | PASS | 301.50 s, 71 cycles, final integrity check and cleanup |
| 30 minutes | PASS by waiver | NOT RUN to duration |
| 2 hours | PASS by waiver | NOT RUN to duration |
| 8 hours | PASS by waiver | NOT RUN to duration |

See the [timing record](../validation/m10/stability.txt) and
[mixed I/O transcript](../validation/m10/mixed-io.txt). The first overnight
attempt failed a five-second message timeout during heavy concurrent
work and a scale transition. Cause not isolated. The second was stopped
at the owner's request. Neither contributes a completed long run.
An active shutdown cancelled a checksum of a 4 GiB + 1 byte fixture.
The I/O trial included root disappearance, watcher recovery, rebuild,
search, archives, hashing, duplicates and storage totals. A renamed
root simulates loss of availability. Physical unplug and power loss
were NOT RUN.

## M10.7 — PASS, Windows distribution

[Package checks and hashes](../validation/m10/package.txt) cover the ZIP
and per-user MSI, isolated portable data, clean installation, upgrade
from 0.0.1 to 0.1.0, both Windows 11 GUIs, uninstall and settings retention.
The release builder verified 120 inputs and collected 302 notices for
466 runtime packages. The clean Windows Server 2025 container started the
packaged backend without development tools as an unprivileged user and
checked SQLite FTS5, 7z and RAR5. A pristine Windows 11 interactive
desktop and real certificate signing were NOT RUN. See the
[release procedure](../RELEASE.md) for commissioning a separate host.

## M10.8 — PASS on a verified push

The [six local checks](../validation/m10/local.txt) passed for the final
product, including 183 top-level tests, zero failures and 48 ignored by
default. One child rerun is excluded. Counts from the following suites
overlap and must not be added to this total.

| Regression | Evidence |
|---|---|
| M0–M3 | Release startup and shutdown, browsing, virtual projections, selection, file and conflict workflows, tabs, panes and restored session |
| M4–M5 | [Native trials](../validation/m10/native.txt), clipboard with one million paths, real Shell menus, task cancellation and [recovery](../validation/m10/recovery.txt) |
| M6–M7 | Real H.264 fixture, image allocation and release, preview cancellation, live Everything result, recursive and [indexed parity](../validation/m10/index.txt) |
| M8–M9.9 | [18 independent archive sets](../validation/m10/native.txt), external 7-Zip verification, encrypted headers, volumes, [tools and transfer coverage](../validation/m10/safety.md) |
| M10 | Performance, resources, recovery, safety, UIA, stability and packaging evidence above |

ContextMenuMaster v0.7 x64 produced genuine owner drawing at 120 DPI
in both themes, 16 cycles each. IContextMenu3 measured 212 × 40,
drew ink three times, opened and highlighted the submenu and released
the DLL after Escape. GDI and USER held at 117 and 49 from cycles 8 to 16.
The [M9.7 exclusions](M9.7-REPORT.md#compatibility-limits-and-prior-failures)
including Bandizip still apply. [Archive capabilities](../ARCHIVES.md)
exclude built-in RAR creation. The optional licensed encoder was NOT RUN.

### Hosted validation

The first [Windows candidate](https://github.com/ananwanan/AnovaFiles/actions/runs/52120853519)
failed the retry identity regression. Change 3166f4d preserves the source
snapshot even with an unavailable destination. The assertion remains.
Candidate `55623529e167a2f51a4ef74824691c186a443df9537ae90e104ac54a9cdb4690`
passed [Windows](https://github.com/ananwanan/AnovaFiles/actions/runs/52122837192)
and [Windows packaging](https://github.com/ananwanan/AnovaFiles/actions/runs/52122837245).
For the final revision use [the branch runs](https://github.com/ananwanan/AnovaFiles/actions?query=branch%3Afeat%2Fm10+event%3Apush)
and run the following from the delivery checkout. Both jobs and the clean
backend must match HEAD before relying on this report.

```powershell
git rev-parse HEAD
git diff --exit-code 45d8c87 HEAD -- Cargo.lock Cargo.toml rust-toolchain.toml LICENSE crates assets packaging docs/licenses
./docs/validation/m10/hosted.ps1
```

The [manual performance workflow](../../.github/workflows/windows-stress.yml)
is separate from regular pushes. Default-branch registration and a suitable
interactive runner are still needed for remote desktop trials. The desktop
measurements here were local. An unsigned Windows x64 technical preview
may proceed under the recorded waiver. No public tag, release or Linux
implementation is part of this delivery.

## Post-merge localization and Shell follow-up, 2026-12-28

Merge `b63d5a4` has the same tree as `feat/m10` at `3fdd01b` and
passed its [Windows push check](https://github.com/ananwanan/AnovaFiles/actions/runs/52150001229).
The following local checks cover the subsequent Shift+right-click and
interface language changes on Windows 11 x64. They are separate from the
earlier ZIP and MSI evidence.

- PASS on the final source tree with `./docs/validation/m7/checks.ps1`.
  Format, locked check, Clippy with warnings denied, workspace tests and
  both builds exited zero. There were 186 top-level passes, no failures
  and 48 ignored tests, excluding the recovery child process. Cargo still
  reports the existing future incompatibility in proc-macro-error2 2.0.1.
- Use the [single-scale commands](../ACCESSIBILITY.md#reproduction) for
  the keyboard, UI Automation and Shell trials. Release executable SHA-256
  `0198CD3A8DF2D51C68AF467B3EF2822D023024192991242AF5FDD3EACCCE1BC0`.
- PASS at 120 DPI in the dark theme for English and Simplified Chinese
  keyboard navigation, modal containment, search, both panes and recovery
  acknowledgement. The trial verified the 80 fixture files. It preceded a
  wording-only change to fit the Chinese search root hint in a compact window.
- The first menu trial failed its ten-second process exit check during a
  concurrent build. Cause undetermined. The next run passed the English
  dark and light trials and Chinese dark trial, including Escape, exit
  and unchanged fixture contents. Windows showed native menus for Shift
  with right-click on the background, folder and file. UI Automation saw
  the right path, original folder name `Copy` and expected selection.
  The Chinese light trial lost foreground after the folder check. Later
  attempts also stopped on foreground checks. No Shell verb was invoked.
- PASS on the isolated Chinese light-theme retest at `01662e4`, 120 DPI.
  The native popups contained 11, 35 and 32 items for background, folder
  and file on this host. Escape, focus restoration, UI Automation labels,
  original names, unchanged fixtures and normal shutdown passed. All four
  combinations passed across separate runs. An uninterrupted four-trial
  repeat was BLOCKED by foreground activity on the shared desktop.
  Reproduce with `--languages` on an idle desktop without concurrent builds.
- NOT RUN for this follow-up at other scales, with spoken Narrator output
  or using rebuilt distribution packages. The owner waiver above is unchanged.
