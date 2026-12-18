# Reproducing M7 on Windows x64

Use VS 2026 Developer PowerShell from the repository root. Tests operate on
temporary data. Desktop trials take foreground input and capture the client
rectangle. Use a disposable unlocked desktop without overlays. Keep the
original display scale and restore it after the trials. Sample output files
in this directory are overwritten. Leave several GB free on the temp volume.
The two million-entry runs can each take several minutes including cleanup.

## Checks and extra trials

```powershell
./docs/validation/m7/checks.ps1
cargo test -p anova-fs --lib --locked million_path_clipboard -- --ignored --nocapture
cargo test -p anova-fs --test operations --locked recycle -- --ignored
cargo test -p anova-fs --lib --locked everything:: -- --include-ignored --nocapture
$env:ANOVA_EVERYTHING="1"
cargo test -p anova-fs --test search --locked
Remove-Item Env:ANOVA_EVERYTHING
cargo test -p anova-fs --release --locked --test operations concurrent_search_load -- --ignored --nocapture
```

The clipboard test uses a separate non-interactive window station. The
Recycle Bin test sends one temporary file to the local bin. The live IPC test
requires a default Everything instance indexing the temporary root. The
ordinary suite also tests a missing instance class and malformed buffers.
The concurrent run creates its own million files, 6000 by 4000 PNG and
1 GiB copy. It checks the task state at first delivery and requires more
progress after the decoded image arrives.

## Release desktop

Use Python 3 with Pillow and psutil. Build the release app first. At 125%
run the following modes separately. The default run uses Shift+F10. Wait
for the native popup to close before continuing. Check both paths and
the North preview, deletion prompts, rename result, South location and
restored browsing state. States uses 7,000 directories. Filters uses
50,001 extra files and a chain beyond the depth limit.

```powershell
python docs/validation/m7/desktop.py
$env:M7_STATES="1"
python docs/validation/m7/desktop.py
Remove-Item Env:M7_STATES
$env:M7_FILTERS="1"
python docs/validation/m7/desktop.py
Remove-Item Env:M7_FILTERS
```

Set Windows Display Scale to 100%, 150% and 200% in turn. Set
`$env:M7_DPI` to the corresponding string 96, 144 or 192 and run
`python docs/validation/m7/desktop.py` at each scale. The short mode
asserts the actual window DPI and captures hits, Quick Look, the rename
dialog and split view. At 192 DPI it adjusts the window to fit the tested
2560 by 1440 display. Remove the variable and restore the original scale.

## Timing

At 125% use the following after building Release. Keep focus on the app.
The script grows one temporary directory from 10k to 100k to 1M files.
It creates each file exclusively and removes the tree on normal exit.

```powershell
cargo test -p anova-fs --release --locked --test search --no-run --message-format=json |
    ForEach-Object {
        $item = $_ | ConvertFrom-Json
        if ($item.executable -and $item.target.name -eq "search") {
            $item.executable | Set-Content target/m7-test-path
        }
    }
python docs/validation/m7/bench.py
```

The headless process retains every hit until completion. A separate desktop
run opens the small parent and submits the explicit test directory.
ANOVA_RESOURCE_TRACE emits GPUI render timestamps via the bounded sample
channel. The script uses contiguous loading frames through the first ready
projection of the expected size. It uses rounded ranks on sorted intervals.
Dropped samples, asynchronous callbacks and idle gaps can distort these
numbers. They measure render calls, not GPU presentation times.

## M7.6 interaction trial

In a fresh PowerShell with the default app window size at 125% scale,
build Release and run the following on an unlocked desktop with Python,
Pillow and psutil. The trial uses its own temporary session and files.
It overwrites only the closeout screenshots in this directory.

```powershell
$env:M7_CLOSEOUT = "1"
try { python docs/validation/m7/desktop.py } finally { Remove-Item Env:M7_CLOSEOUT }
```

Inspect the five captures. Expect two needle.txt rows under different
parents, the same rows after invalid input, a completed search after
correction, selection in the chosen parent and matching Quick Look text.
