# M6 Windows validation

## Local stage gates at 79e8e0c

**PASS M6.0–2 locally.** Windows x64 MSVC. The [six commands](../validation/m6/checks.txt) exited zero (51 tests passed, 15 ignored). The proc-macro-error2 future compatibility warning remains. Hosted and final milestone acceptance are separate.

* M6.0 [1 GiB copy](../validation/m6/copy.txt) delivered the last of 500 requests in 120.84 ms while copying. The independent conflict test, stale IDs, access denial, lock, deletion, replacement, Unicode, long paths and [link](../validation/m6/link.txt) tests passed. The separate [million-file worker trial](../validation/m6/million.txt) sorted in 852.85 ms. This was not a simultaneous million-entry GUI trial.
* M6.1 [Selected lines](../validation/m6/192-selected.png) copied via Ctrl+C and matched the fixture in the [extra trial](../validation/m6/extra.txt). End reached line 481. File changes showed empty, binary and truncated states. See 192-check screenshots.
* M6.2 Four formats, alpha and EXIF tests passed. [Fit](../validation/m6/192-image.png), actual pixels and keyboard pan were exercised. Replacing the PNG updated dimensions and corrupt input produced an error. [8000 × 4000](../validation/m6/limit.png) rendered. Headless [decode](../validation/m6/decode.txt) including debounce took 148.21 ms with sampled peak 130400256 private bytes including the 128000000-byte output. Sampling can miss transient allocations.
* [Before](../validation/m6/before.json) and [after](../validation/m6/profile.json) large-frame cache bypass, process peak fell from 680054784 to 551763968 bytes. Dedicated GPU usage rose from 43851776 to 174915584 and returned to 43835392. Final private bytes were 163655680. Short runs include GPUI and driver allocations and do not prove leak freedom. Profile preceded the metadata-check refactor.
* Release desktop trials on 79e8e0c at 96, 120, 144 and 192 DPI opened an old session, toggled preview, tested both themes, split and switched tabs. Each DPI prefix in [evidence](../validation/m6/) includes screenshots and process samples. Initial samples can include startup. Early foreground and DPI capture failures were rerun with focus checks and physical client coordinates.

