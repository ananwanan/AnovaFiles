# M9 Windows reproduction

Run from the repository root in a fresh VS 2026 Developer PowerShell
on Windows x64. The local trials used Rust 1.100.0, an i5-12600KF and
NTFS temporary storage. Use a fixed local TEMP volume and at least
8 GiB free. For the extra link probes enable Windows Developer Mode
or use an account with symlink privileges. Python requires psutil and
Pillow. Select the SDK path installed on the machine. The ignored workloads are separate from CI.

~~~powershell
$env:GPUI_FXC_PATH = 'C:\Program Files (x86)\Windows Kits\10\bin\10.0.28000.0\x64\fxc.exe'
& docs/validation/m7/checks.ps1
cargo test --release --locked -p anova-core rename::tests::scale -- --ignored --nocapture
cargo test --release --locked -p anova-fs --lib operations::batch -- --include-ignored --nocapture --test-threads 1
python -X utf8 docs/validation/m8/scale.py
python -X utf8 docs/validation/m9/performance.py
~~~

The last script includes compact, fsutil sparse, icacls and a junction
created inside a temporary fixture. It measures the test subprocess with
psutil. Peak working set covers the entire test including setup. The
handle count is the maximum observed at approximately 50 ms intervals.
The large file trial uses set_len, so reads can be served from zero
pages and system cache. The wide test creates 100 folders of 1,000
files each, one third empty. It runs two passes without cache flushing.

The separate stage_metrics replay in additional.txt exercises all
49 tiles after the two performance runs highlighted a degenerate
all-Other layout. To reproduce only that test run the following command.

~~~powershell
cargo test --release --locked -p anova-fs --test tools stage_metrics -- --exact --ignored --nocapture
~~~

## Native regressions

The repository drive must differ from TEMP for cross_volume. The Shell
tests require a local Recycle Bin and Windows PNG thumbnails.

~~~powershell
$env:ANOVA_SECOND_VOLUME = (Resolve-Path target).Path
foreach ($test in 'transfer_and_thumbnail_during_checksum','cross_volume','preview_during_large_copy','recycle') {
    cargo test --release --locked -p anova-fs --test operations $test -- --ignored --exact --nocapture
    if ($LASTEXITCODE) { throw $test }
}
$env:ANOVA_STRESS_ENTRIES = 1000000
cargo test --release --locked -p anova-core view::tests::synthetic_projection_stress -- --exact --ignored --nocapture
cargo test --release --locked -p anova-fs --test local directory_and_dangling_file_symlinks -- --exact --ignored --nocapture
cargo test --release --locked -p anova-fs --test operations symbolic -- --exact --ignored --nocapture
cargo test --release --locked -p anova-fs --lib preview::regression::link -- --exact --ignored --nocapture
cargo test --release --locked -p anova-fs --test tools links_and_live_replacement -- --exact --ignored --nocapture
cargo test --locked -p anova-fs --lib journal:: -- --nocapture
~~~

## Desktop

Use an unlocked test desktop with the primary display at 2560 by 1440
and initially at 125%. Keep focus on the test app. The probes write
the clipboard and recycle disposable files. The batch regression also
confirms permanent deletion of one generated file in an isolated pane.
The drive trial maps an unused letter to its own disposable directory
with subst and removes the mapping in finally. The harness redirects
LOCALAPPDATA, checks the foreground process and
validates sentinels. It saves unedited client captures in the output
directory. The matrix uses Windows Settings UI Automation in English
or Simplified Chinese and restores the original scale in a finally block.

~~~powershell
$env:M9_OUT = Join-Path $env:TEMP 'anova-m9-trial'
$env:M9_DPI = 120
$env:M9_LIGHT = 0
function Invoke-ToolTrial {
    python -X utf8 docs/validation/m9/desktop.py
    if ($LASTEXITCODE) { throw 'Desktop trial failed' }
}
foreach ($env:M9_EXTRA in 'files','drive','large','shutdown','stress','manifest','replace','preview') {
    Invoke-ToolTrial
}
$env:M9_EXTRA = $null
foreach ($env:M9_RECYCLE in 'changed','recycled') { Invoke-ToolTrial }
$env:M9_RECYCLE = $null
$env:M9_REGRESSION = 1
Invoke-ToolTrial
$env:M9_REGRESSION = $null
$env:M8_OUT = $env:M9_OUT
$env:M8_DPI = 120
foreach ($env:M8_TRIAL in 'smoke','compete','cancel') {
    python -X utf8 docs/validation/m8/desktop.py
    if ($LASTEXITCODE) { throw $env:M8_TRIAL }
}
$env:M8_TRIAL = $null
& docs/validation/m9/matrix.ps1 -Trials matrix,keyboard,navigation,stress,manifest,shutdown -OutputDirectory (Join-Path $env:M9_OUT matrix)
~~~

Inspect the maximized view and both resized captures for each tool,
including focus contrast, readable details, table alignment, available
list height and selected tile borders. Verify the first row after
drilling and compare the wheel captures. For an individual replay set
M9_DPI to the actual window DPI, M9_LIGHT to 0 or 1, and M9_EXTRA to
matrix, keyboard, navigation, stress, manifest or shutdown before
Invoke-ToolTrial. The individual logs include application version and DPI. Captures show
the GPUI client area.

To repeat the longer run at 125% dark after restoring the original DPI,
use the same PowerShell session as the desktop procedure.

~~~powershell
$env:M9_DPI = 120
$env:M9_LIGHT = 0
$env:M9_EXTRA = 'stress'
$env:M9_RUNS = 30
$env:M9_OUT = Join-Path $env:TEMP 'anova-m9-long'
Invoke-ToolTrial
$env:M9_RUNS = $null
$env:M9_EXTRA = $null
~~~

## Capture index

Each row links to the maximized checksum view, normal duplicate finder
and compact disk analyzer. The matrix trace also covers the other sizes.

| DPI | Theme | Checksums | Duplicates | Disk usage |
| ---: | --- | --- | --- | --- |
| 96 | Dark | [Maximized](96-dark-4-checksums.png) | [Normal](96-dark-4-duplicates-normal.png) | [Small](96-dark-4-storage-small.png) |
| 96 | Light | [Maximized](96-light-4-checksums.png) | [Normal](96-light-4-duplicates-normal.png) | [Small](96-light-4-storage-small.png) |
| 120 | Dark | [Maximized](120-dark-4-checksums.png) | [Normal](120-dark-4-duplicates-normal.png) | [Small](120-dark-4-storage-small.png) |
| 120 | Light | [Maximized](120-light-4-checksums.png) | [Normal](120-light-4-duplicates-normal.png) | [Small](120-light-4-storage-small.png) |
| 144 | Dark | [Maximized](144-dark-4-checksums.png) | [Normal](144-dark-4-duplicates-normal.png) | [Small](144-dark-4-storage-small.png) |
| 144 | Light | [Maximized](144-light-4-checksums.png) | [Normal](144-light-4-duplicates-normal.png) | [Small](144-light-4-storage-small.png) |
| 192 | Dark | [Maximized](192-dark-4-checksums.png) | [Normal](192-dark-4-duplicates-normal.png) | [Small](192-dark-4-storage-small.png) |
| 192 | Light | [Maximized](192-light-4-checksums.png) | [Normal](192-light-4-duplicates-normal.png) | [Small](192-light-4-storage-small.png) |

The 120 DPI dark probes show [active ancestors](120-dark-4-live-folders.png),
[before](120-dark-4-before-wheel.png) and [after](120-dark-4-after-wheel.png)
wheel input, [verification errors](120-dark-4-manifest.png),
[cancellation](120-dark-4-cancelled.png), [Quick Look](120-dark-4-quick.png),
[review](120-dark-4-review.png), [changed keeper refusal](120-dark-4-changed.png)
and [results after recycling](120-dark-4-recycled.png).

## Hosted status

Use GitHub CLI with repository read access. The Windows workflow runs
on push. Query the delivered commit after publication.

~~~powershell
gh run list --commit (git rev-parse HEAD) --workflow Windows --json headSha,status,conclusion,url
~~~
