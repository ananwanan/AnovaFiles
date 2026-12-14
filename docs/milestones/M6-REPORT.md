# M6 Windows validation

## Acceptance summary

The Windows trials passed for the declared provider subset. Final acceptance also requires a green [hosted Windows run](https://github.com/ananwanan/AnovaFiles/actions/workflows/windows.yml?query=branch%3Afeat%2Fm6) for the delivered revision. This report records local results independently of the workflow. No other OS was tested.

## Final implementation at 42a1b94

Windows 11 Pro build 26300, Intel Core i5-12600KF, RTX 4060 Ti, Rust 1.100.0 x64 MSVC.
Baseline 60b0c2b merged M5 via PR #8. [Baseline CI](https://github.com/ananwanan/AnovaFiles/actions/runs/49282483891) passed. No mandatory M5 regression identified.
[Initial stage CI](https://github.com/ananwanan/AnovaFiles/actions/runs/49286702213) passed. [Windows validation of the final implementation](https://github.com/ananwanan/AnovaFiles/actions/runs/49289346800) covers all six commands.

| Gate | Result | Evidence |
| --- | --- | --- |
| Workspace | PASS | [Final local log](../validation/m6/final-checks.txt). Six zero exit codes. 52 tests passed, 16 ignored in the default run. |
| Worker and providers | PASS | [Additional release tests](../validation/m6/provider-tests.txt) including real link rejection, H.264 sample delivery and both copy tests. Latest of 500 arrived in 128.35 ms during a 1 GiB copy. |
| M6.3 PDF | PASS for tested scope | [First](../validation/m6/192-pdf-first.png), [next](../validation/m6/192-pdf-next.png), [back](../validation/m6/192-pdf-back.png), [corrupt replacement](../validation/m6/192-pdf-corrupt.png). Initial 1600-unit request produced 2880 pixels at 200%. Lowered to 800 and checked output. Retest produced 1078 by 1440. |
| M6.4 audio | PASS for WAV | [Playback](../validation/m6/192-wav-play.png), [later](../validation/m6/192-wav-later.png), [stop](../validation/m6/192-wav-stopped.png). [Application session meter](../validation/m6/meter.txt) peaked at 0.125 across 20 readings. Listening quality was not assessed. |
| M6.4 video | PASS for silent H.264 MP4 | [Frame A](../validation/m6/192-mp4-play.png), [frame B](../validation/m6/192-mp4-later.png), [stop](../validation/m6/192-mp4-stopped.png). Initial failure on a 640 by 368 padded decoder output was fixed by validating layout and copying active rows for 640 by 360. |
| Quick Look and session | PASS | [Temporary preview](../validation/m6/192-quick.png), [Escape](../validation/m6/192-quick-close.png), [multiple selection](../validation/m6/192-quick-multiple.png), [IME](../validation/m6/192-quick-input.png), [rename](../validation/m6/192-quick-modal.png). [Drag](../validation/m6/192-after-drag.png) saved [306 logical pixels](../validation/m6/resize.txt). Automated old/new session tests passed. |

### Release desktop measurements

[DPI runs](../validation/m6/dpi.txt) used the same Release executable. All four exited normally.
Peaks are independent maxima sampled every 50 ms. Final means after tab switching with additional tabs still open.
Other build and fixture work was running on this host. This is a short stress sample, not an idle benchmark.

| Scale | Peak private bytes | Final private bytes | Peak threads | Peak handles | Visual evidence |
| --- | ---: | ---: | ---: | ---: | --- |
| [100%](../validation/m6/96-samples.json) | 143200256 | 138653696 | 57 | 1038 | [Text](../validation/m6/96-text.png), [pan](../validation/m6/96-pan.png) |
| [125%](../validation/m6/120-samples.json) | 158892032 | 156442624 | 58 | 1042 | [Selection](../validation/m6/120-selected.png), [light](../validation/m6/120-light.png) |
| [150%](../validation/m6/144-samples.json) | 176312320 | 172584960 | 58 | 1045 | [Image](../validation/m6/144-image.png), [split](../validation/m6/144-split.png) |
| [200%](../validation/m6/192-samples.json) | 170385408 | 166756352 | 56 | 1038 | [Actual](../validation/m6/192-actual.png), [after](../validation/m6/192-after.png) |

## Local stage gates at 79e8e0c

**PASS M6.0–2 locally.** Windows x64 MSVC. The [six commands](../validation/m6/checks.txt) exited zero (51 tests passed, 15 ignored). The proc-macro-error2 future compatibility warning remains. Hosted and final milestone acceptance are separate.

* M6.0 [1 GiB copy](../validation/m6/copy.txt) delivered the last of 500 requests in 120.84 ms while copying. The independent conflict test, stale IDs, access denial, lock, deletion, replacement, Unicode, long paths and [link](../validation/m6/link.txt) tests passed. The separate [million-file worker trial](../validation/m6/million.txt) sorted in 852.85 ms. This was not a simultaneous million-entry GUI trial.
* M6.1 Selected lines (also shown in the [final rerun](../validation/m6/192-selected.png)) copied via Ctrl+C and matched the fixture in the [extra trial](../validation/m6/extra.txt). End reached line 481. File changes showed empty, binary and truncated states. See 192-check screenshots.
* M6.2 Four formats, alpha and EXIF tests passed. [Fit](../validation/m6/192-image.png), actual pixels and keyboard pan were exercised. Replacing the PNG updated dimensions and corrupt input produced an error. [8000 × 4000](../validation/m6/limit.png) rendered. Headless [decode](../validation/m6/decode.txt) including debounce took 148.21 ms with sampled peak 130400256 private bytes including the 128000000-byte output. Sampling can miss transient allocations.
* [Before](../validation/m6/before.json) and [after](../validation/m6/profile.json) large-frame cache bypass, process peak fell from 680054784 to 551763968 bytes. Dedicated GPU usage rose from 43851776 to 174915584 and returned to 43835392. Final private bytes were 163655680. Short runs include GPUI and driver allocations and do not prove leak freedom. Profile preceded the metadata-check refactor.
* Release desktop trials on 79e8e0c at 96, 120, 144 and 192 DPI opened an old session, toggled preview, tested both themes, split and switched tabs. The later 42a1b94 run replaced those basic DPI screenshots and samples in [evidence](../validation/m6/). Initial samples can include startup. Early foreground and DPI capture failures were rerun with focus checks and physical client coordinates.

## Combined load and retention

* PASS [Desktop stress](../validation/m6/stress.json) and [run log](../validation/m6/stress.txt) with a [million-file target](../validation/m6/192-stress-start.png). The harness requested a 2 GiB copy, started changing selection 200 ms later and sent four preview toggles. [The first capture after the key burst](../validation/m6/192-stress-busy.png) already showed completion. The destination had the expected size and the task reported one success without skips or failures. The target was present at the first check after 2.77 seconds. This is an upper bound, not a precise transfer latency. [Tab return](../validation/m6/192-stress-restored.png) followed. Peak private bytes 281280512, 58 threads, 1050 handles across 444 samples. File contents were not hashed. The [independent copy trial](../validation/m6/provider-tests.txt) specifically confirmed a running copy at delivery.
* PASS [Repeated selection](../validation/m6/retention.json) for 101 image/text cycles including 21 hide/show pairs. Private bytes at cycles 0, 10 and 100 were 166436864, 170745856 and 170045440. Threads went from 53 to 48 and handles from 994 to 989. No sustained increase was apparent after warmup. No long-term guarantee follows from this run.

## Scope and limitations

* FAIL in preliminary trials only. DPI coordinate capture, focus acquisition, PDF output scaling and padded H.264 video failures were corrected and rechecked. Shell artwork emitted libpng iCCP warnings during desktop trials.
* BLOCKED on machines without required Windows PDF or media components. No such blocker was seen on this host. There is no bundled codec fallback.
* NOT RUN on other operating systems, Windows N without the feature pack, physical disconnects, protected media, arbitrary codec and PDF variants, long-duration soak, crash or power-loss injection, exhaustive malformed-input fuzzing, and independent listening assessment.
* PDF and media trials ran at 200%. Basic text/image and split-pane interaction ran at all four scales. Codec calls can outlast cancellation. Limits apply to accepted payloads and requested output. Native decoders are in-process and their internal allocations are not hard-capped by the cache. See [architecture and backend rationale](../ARCHITECTURE.md).
* The text highlighter is lexical. Selection copies full lines. The viewer can replace malformed code units or a partial final character at the size limit. A mixed binary file can evade heuristics. File replacement checks do not eliminate TOCTOU races. Watcher recovery inherits the M4 limitations.
* Only one page at a time, WAV playback and a short silent H.264 MP4 sample are supported. No PDF scripting, password entry, media seeking, synchronized MP4 audio or general player support.
* Reproduction commands, fixtures and environment switches are in [validation instructions](../validation/m6/README.md). Windows CI for later evidence-only changes is listed in [branch history](https://github.com/ananwanan/AnovaFiles/actions/workflows/windows.yml?query=branch%3Afeat%2Fm6).
