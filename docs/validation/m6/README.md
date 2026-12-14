# Reproduce preview validation

Run from the repository root on an unlocked Windows x64 desktop with a disposable account. Build the Release binary first. The harness controls foreground input and takes client-area screenshots. Leave the desktop alone until it exits. Each run creates fresh temporary data and an isolated LOCALAPPDATA. Outputs overwrite the corresponding evidence in this directory. Use a clean checkout for comparisons.

## Local commands

```powershell
cargo fmt --all -- --check
cargo check --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
cargo build --workspace --release --locked
cargo test -p anova-fs --release --lib --locked preview:: -- --include-ignored
cargo test -p anova-fs --release --locked --test operations preview_during -- --include-ignored --nocapture
$env:ANOVA_STRESS_ENTRIES = '1000000'
cargo test -p anova-fs --release --locked --test local real_directory_stress -- --ignored --nocapture
```

Link tests require symlink privileges. The operations test writes 1 GiB. The million-file case can take several minutes for creation and cleanup. The default suite skips these tests.

## Desktop and process tests

Use Python 3 with Pillow and psutil. ReportLab, imageio-ffmpeg and pycaw are optional test utilities for PDF, media fixture generation and audio metering. The application does not load these packages. The GPU profile uses PowerShell 7 GPU Process Memory counters. No network is needed after setup.

```powershell
python -m pip install Pillow psutil reportlab imageio-ffmpeg pycaw
python docs/validation/m6/decode.py
python docs/validation/m6/desktop.py
```

For the last command, set Windows display scale to 100%, 125%, 150% and 200% in turn, relaunch each time and restore the original setting. Verify 96, 120, 144 and 192 DPI respectively. Compare text, selected lines, image fit, original size, pan, light mode, split view and the final tab state. Inspect the samples JSON. The ordinary run sends 60 rapid arrow keys, six toggles and three new-tab/switch pairs.

Set **one** of the following environment variables to 1 for a separate run. For example, in a new PowerShell session run `$env:M6_QUICK='1'` then `python docs/validation/m6/desktop.py`. Remove that variable before the next mode.

| Variable | Expected evidence |
| --- | --- |
| M6_QUICK | Temporary preview, Escape, rename dialog, multi-selection, filter input |
| M6_RESIZE | Drag the panel edge at 200% and assert saved width under 360 |
| M6_EXTRA | Replaces clipboard with fixture lines. Use an empty test clipboard. Check End, empty, binary, truncated, updated and corrupt file screenshots |
| M6_PROFILE | 32 million pixel PNG with process and GPU measurements. Compare the same workload before and after large-frame admission changes |
| M6_PDF | Two generated pages, forward and back, corrupt replacement |
| M6_MEDIA | Six-second generated WAV and H.264 MP4. Start, compare positions or frames and stop. Also set M6_METER to 1 for a per-process audio peak |
| M6_RETENTION | 101 image/text round trips and 21 hide/show pairs with readings every ten cycles |
| M6_STRESS | Create a million real files in the destination pane, copy 2 GiB across, change selection, toggle preview and switch tabs. Keep several GiB free on the temp drive. Wait through cleanup |

For the isolated native video test set M6_VIDEO_FIXTURE to a disposable 640 by 360 H.264 MP4 generated from the FFmpeg testsrc2 filter at 24 fps for one second, then run `cargo test -p anova-fs --release --lib --locked test_movie -- --ignored`.

Treat clipboard, media playback, active windows and display configuration as interactive desktop state. The automated release runs used a fresh process for each mode. Audio monitoring reads only the application session peak. The machine volume is not changed.
