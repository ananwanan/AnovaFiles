# AnovaFiles

AnovaFiles is a native Windows file manager built with Rust and GPUI.
[Advanced tools](#advanced-tools-on-windows) include batch rename, checksums,
duplicate detection and disk usage analysis.
This Windows development branch also includes opt-in SQLite search, native
Shell menus and ZIP, 7z and RAR browsing.
[M9 acceptance](docs/milestones/M9.9-REPORT.md) covers the Windows
desktop, [100,000-file measurements](docs/milestones/M9.9-REPORT.md#100000-files-on-ntfs),
[third-party menu compatibility](docs/milestones/M9.7-REPORT.md)
and the required [Windows check for the exact commit](docs/validation/m9.9/hosted.ps1).
See [advanced tool limitations](docs/milestones/M9-REPORT.md).

## Windows release hardening

The [M10 report](docs/milestones/M10-REPORT.md) covers Windows x64 preview
acceptance. Both five-minute workloads passed. The owner deferred the
30-minute, two-hour and overnight stability trials.
See [performance](docs/PERFORMANCE.md), [keyboard and screen reader support](docs/ACCESSIBILITY.md),
[recovery](docs/RECOVERY.md) and [installation](docs/PACKAGING.md).
The [release checklist](docs/RELEASE.md) covers verification and upgrade instructions.

Press **Ctrl+J** to inspect unfinished operations. Review the source, destination
and any recorded stage before dismissing a notice. **Alt+Shift+R** requests
acknowledgement and a second press confirms it. Dismissal never replays a
write or removes a file. See [recovery](docs/RECOVERY.md) for remedies.

## Interface language

AnovaFiles starts in Simplified Chinese on Windows systems with Chinese
as the user's display language. Other display languages default to English.
To override this choice for a launch, set `$env:ANOVA_LANG='zh-CN'` or
`$env:ANOVA_LANG='en'` in PowerShell before starting the app. Remove the
override with `Remove-Item Env:ANOVA_LANG`. Windows Shell menus, extension
commands and system diagnostics follow their providers' language settings.
Some technical details from workers remain in English.

## Batch Rename

Select siblings in one local folder. Press **F2** with multiple items or
**Ctrl+Alt+R** with one or more. Single-item F2 still opens quick rename.
The toolbar also offers **Batch Rename**.
Ctrl+Shift+R still reopens a closed tab. Archive members, mixed folders,
links, reparse points and case-sensitive directories are unsupported.

Start with a prefix or choose a different rule. **Ctrl+N** adds a rule,
**Ctrl+Tab** selects the next one. Reorder, disable or remove rules in
the left panel. Up to 32 rules run top to bottom. **Filename only**
preserves the last extension. A leading dot alone does not start an
extension. Directory names are treated as a whole and skip extension
edits. Positions count Unicode scalar values from zero, so a combined
character or emoji sequence may span several positions.

* Replace text once or everywhere, optionally ignoring case. Regex mode
  uses Rust regex and supports captures such as `$1` and `${name}`.
* Add a prefix, suffix or insertion. Trim whitespace, remove a range
  or remove characters from either end. Change case or capitalize.
* Number items in native path order with a signed step, width, separator
  and position. Leave the position empty to append.
* Use Template with Full filename, e.g. `Vacation_{index:04}.{ext}`.
  The first JPG becomes `Vacation_0001.jpg`. The dot before an empty
  extension disappears. Tokens include the original stem `{name}`,
  original suffix `{ext}`, one-based `{index}`, parent folder `{parent}`
  and UTC date `{date}` (YYYY-MM-DD). Preview freezes the names.

Filter changed or conflicting rows without renumbering. Click a row for
its full names and reason. Resolve every conflict before **Apply**
(**Ctrl+Enter**). Escape closes the editor. Follow the job in Tasks
(Ctrl+J) and cancel with Alt+X. Use **Ctrl+Alt+U** in the list or
**Undo batch** in Tasks for the latest successful batch in this session.
Clearing history discards Undo. Changed sources or occupied names can
block Apply or Undo. No automatic overwrite or job-wide atomicity.

After interruption, keep any `.anova-rename-*.tmp` files and
`.anova-rename-*.jsonl` journal. Temporary names may contain your
original data. Follow the [recovery steps](docs/ARCHITECTURE.md#batch-recovery).

## Archives on Windows

Open a ZIP, 7z or RAR4/5 file with Enter or double-click. Use Backspace
or Alt+Up for the parent, Alt+Left/Right for history and F5 to reload.
Select entries for **Extract selected**, **Space** for bounded preview,
or choose **Test archive**. Choose the first part of a split archive.
A password is kept for the open view and its jobs.

**Ctrl+Alt+A** opens 7z creation for selected files or folders. Choose
Store or LZMA2, solid mode, encryption or split volumes. Reading 7z and
RAR works without external tools. RAR creation requires an explicitly
configured, licensed Rar.exe and remains unverified. Check the
[capability matrix, size limits and recovery notes](docs/ARCHIVES.md).

### Classic ZIP shortcuts

Return to the physical folder to use the following commands. The single-pane
toolbar also has **Create ZIP** and **Extract ZIP** buttons.

* **Ctrl+Alt+Z** packs 1–256 regular files from this folder, using Store
  (no compression). The first filename in native path order gets a .zip
  suffix for the new archive. Folders and links are rejected.
* **Ctrl+Alt+E** extracts one classic ZIP into a new sibling directory
  named after the ZIP with an additional .extracted suffix. Supports Store
  and Deflate with ordinary files and directories, ASCII or marked UTF-8
  names, up to 256 members, 64 MiB per file, 256 MiB total and 100:1
  expansion. Extra fields, descriptors, encryption, split archives,
  ZIP64, links and ambiguous paths are refused.
* Open Tasks with **Ctrl+J** and press **Alt+X** to cancel. Existing
  outputs block the operation. Retry by submitting again with a free
  output name. A partial result can leave committed files. A crash
  can leave .anova-*.tmp files. Inspect the destination before retrying.

Only extract trusted files. The app does not propagate Windows Internet
zone information or scan contents for malware. See the
[M8 report](docs/milestones/M8-REPORT.md) for validation and limits.

## Search by filename

**Ctrl+Shift+F** opens advanced search. Leave the root blank for the current
folder or enter an absolute folder or drive such as `D:\`. Toggle **Tree**
to **Folder only** to skip descendants. Press Enter in any search field or click
**Search**. **Stop** keeps results already delivered. **Close** or F5
returns to browsing. **Ctrl+F** still filters the displayed list.

By default a name contains the typed text, ignoring case. **Case** makes
matching case-sensitive. **Glob** matches the whole filename with `*` for
any sequence and `?` for one character. For example, try `report-??.csv`.
Use **All** to cycle files and folders. Extension takes one suffix such as txt or .txt. Use Filename with Glob
for `*.txt` or `*.tar.gz`. Invalid filters keep the previous results. Size
limits are inclusive bytes for files. Dates include both UTC days. Set
Show hidden files before searching to enter hidden folders.

The status line describes the submitted search. Editing fields does not
change the current results until Search. **Locate** opens the parent and selects the hit if still visible. Select a row for
**Copy paths**, or use the usual file commands and Space for Quick Look.
Stop or finish before renaming or deleting. Paste and New still target
the browsing directory. A search is a snapshot. Rerun it after external
changes. A truncated search stops early at 50,000 hits or 32 MiB of
accounted payload. A partial search skipped unreadable entries or subtrees.
Search does not read file contents or resume after restart.

For local offline search, choose **Index** to add an explicit folder.
The database stores names, paths and metadata under the user profile.
Choose Auto, SQLite, Recursive or Everything. Auto falls back to recursive
search for scopes without a ready index. See [index management, privacy
and recovery](docs/INDEXING.md). No drives are enrolled by default.

Everything is optional. To opt into traversal hints via the environment set
`$env:ANOVA_EVERYTHING='1'` before starting AnovaFiles to send eligible
drive-rooted search paths and simple filename terms to the local Everything
IPC endpoint. It may change traversal order. Full enumeration still runs
and may be slower with the extra IPC. No SDK installation, new index or
network service is required.

See [M7 validation](docs/milestones/M7-REPORT.md).

## File preview

Click **Preview** beside Split or use **Ctrl+Alt+P**. Drag the divider to resize.
The active pane supplies one selected file. The panel width and visibility
are saved in the existing session. In the file list, **Space** opens a temporary
Quick Look for one regular file. Escape or Space returns to the list.
**Alt+F6** focuses preview, **F6** returns to files. Alt+P still pauses tasks.

| Content | Controls and limits |
| --- | --- |
| Text, source, logs and configuration | UTF-8 or BOM UTF-16. Invalid sequences use replacement characters. Binary data is rejected heuristically. Only the first 2 MiB are read for text. Click a line, Shift+click to extend, Ctrl+C to copy complete lines. Use arrows, Shift+Up/Down, Page Up/Down, Home and End. Left/Right shift the visible byte window. |
| PNG, JPEG, BMP and WebP | Fit with 0, actual pixels with 1, zoom with + or -, pan with arrows. Up to 32 million pixels, 8192 per axis. |
| PDF | Page Up/Down loads one page at a time. Image controls also work. Password prompts and interactive content are unsupported. |
| WAV and H.264 MP4 | Press Enter in preview to play or stop up to five seconds. MP4 is silent, up to 1280 × 720, with sampled video frames. Codec availability varies. |

Image, PDF and supported media inputs are limited to 32 MiB each.
Preview is read-only. See [M6](docs/milestones/M6.md) and its
[validation report](docs/milestones/M6-REPORT.md) for tested configurations and risks.

## Task center

Open Tasks with Ctrl+J. Select a job with Alt+Shift+Up or Down. Alt+P
pauses or resumes eligible transfers at safe checkpoints. Alt+X cancels
the selected job, including queued work. A pending native call can delay
cancellation. Closing a tab leaves the task running.

During a conflict, use Alt+S to skip, Alt+K to keep both, Alt+R to
replace, Alt+A to toggle apply-to-all for this task or Escape to cancel.
With the center open and idle, Alt+R retries the displayed failed regular
file copy. Check its source and destination first. Retries require the
original source identity and ask again about collisions. Completed
changes remain on disk.

Alt+Shift+C clears idle history and forgets in-memory retry candidates.
The latest 32 summaries live in `tasks.json` in the active profile.
The installed edition defaults to `%LOCALAPPDATA%\AnovaFiles`. An absolute
`ANOVA_DATA_DIR` overrides that location. The portable edition always uses
`Data` beside the executable.
An interrupted entry means the final outcome is unknown. Inspect both
locations before starting another operation.

## Windows setup

Use Windows 11 x64 with Direct3D 11 support, Git and rustup. In Visual Studio
2026 or Build Tools 2026, install **Desktop development with C++**, the MSVC
x64/x86 build tools, and Windows SDK **10.0.26100.0** or **10.0.28000.0** with
the x64 FXC shader compiler. Open **Developer PowerShell for VS 2026**.

Use the **x86_64-pc-windows-msvc** host. The repository pins Rust **1.100.0**
with rustfmt and Clippy. Cargo uses Rust edition 2024 and the committed
lockfile. If GPUI cannot locate FXC, run the following in the developer shell.
Adjust the SDK version in the command to match the locally installed SDK.

```powershell
$sdkRoot = (Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots').KitsRoot10
$env:GPUI_FXC_PATH = Join-Path $sdkRoot 'bin\10.0.26100.0\x64\fxc.exe'
Test-Path -LiteralPath $env:GPUI_FXC_PATH
```

## Build, run and test

```powershell
rustup show
cargo fmt --all -- --check
cargo check --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
cargo build --workspace --release --locked
cargo run -p anova-app --locked
```

To run the optimized build, use `cargo run -p anova-app --release --locked`.
Run `cargo test -p anova-core -p anova-fs --locked` for headless domain and filesystem tests.
The [Windows workflow](.github/workflows/windows.yml) runs the build and test
commands. The [manual smoke test](docs/milestones/M1-REPORT.md#manual-gui-smoke-test)
covers rendering and native window behavior.

## Workspace

| Crate | Responsibility |
| --- | --- |
| `anova-app` | Native window lifecycle, composition, and structured diagnostics |
| `anova-ui` | GPUI shell, virtualized details list, design tokens, keyboard actions, and worker handoff |
| `anova-core` | Native path identity, navigation, sorting, selection, and filesystem service contract |
| `anova-fs` | Windows locations, directory enumeration, and bounded background work |

The UI uses [GPUI 0.2.2](https://crates.io/crates/gpui/0.2.2) and
[GPUI Component 0.5.1](https://crates.io/crates/gpui-component/0.5.1) for text
editing and its root view. Both are Apache-2.0 crates. Startup and shutdown
diagnostics use tracing 0.1.44 and tracing-subscriber 0.3.23.

## Browser controls

- Choose a known folder or drive in the sidebar. Press **Ctrl+L** to enter
  an absolute folder path. Double-click a folder or select it and press **Enter**.
- Use **Alt+Left**, **Alt+Right**, and **Alt+Up** for Back, Forward, and Parent.
  Mouse Back and Forward buttons also navigate history. Press **F5** to
  refresh. An invalid path keeps the current listing.
- Drag the scrollbar at the right edge of the file list to move quickly
  through long directories. The wheel follows the system line count using
  the file row height.
- Press **Ctrl+F** to filter filenames. Click any column heading to sort.
  The toolbar toggles hidden entries.
- Press **F6** to focus the list. Select with arrows or click, toggle with
  **Ctrl+click**, extend with **Shift+click** or **Shift+arrow**, select all
  visible items with **Ctrl+A**, and clear selection with **Esc**.
- Press **Ctrl+Shift+T** to switch themes.

## Tabs and split view

- **Ctrl+T** opens the current folder in a new tab. **Ctrl+W**, the close
  button or a middle click closes a tab. Closing the last tab closes the window.
  If tasks are pending, close again after cancellation finishes.
- **Ctrl+Tab** and **Ctrl+Shift+Tab** cycle in either direction. **Ctrl+1**
  through **Ctrl+8** jump by position. **Ctrl+9** goes to the last tab.
  The strip follows the active tab and displays arrows when it overflows.
- Right-click a tab for Duplicate, Left, Right, Close and Reopen.
  **Ctrl+Shift+R** reopens the most recently closed tab. The window keeps
  ten recent layouts and accepts up to 100 open tabs.
- **Ctrl+Shift+S** toggles Split. Drag the divider to resize. Single keeps
  the left pane. Click a pane or use **Ctrl+F6** to switch. The highlighted
  pane drives the toolbar, locations and status. Compact lists show name
  and size. Use single view for all column headings.
- Select files and use **Ctrl+Shift+C** to copy or **Ctrl+Shift+M** to
  move directly to the other folder. The system clipboard stays intact.
  Tasks continue when tabs close. Conflict prompts show the original paths.
- The app restores open tabs, view settings, theme and up to 32 locations
  per pane from `session.json` in the active profile. The file contains
  private paths and filters. To reset, close the app and move the file aside.
  Unsupported or invalid files disable saving for that run. Use Ctrl+L
  to leave a folder that is no longer accessible.

## Working with files

Focus the list with **F6**. Use the toolbar for app commands. Right-click
with or without Shift, or press **Shift+F10**, for the [Windows Shell menu](docs/SHELL-INTEGRATION.md).
Shell extensions run inside the process and may hang, crash or invoke their
own operations. Use app commands for AnovaFiles confirmations and conflicts.

Choose **Grid** or **Details** above the listing in each pane. Visible
folders refresh automatically. Use **F5** if a provider stops notifying.
Drag selected items onto a pane or tab to copy. Hold **Shift** to move.
Drag outside the window to use Explorer's native effects. Hold **Ctrl**
to request a copy. External programs control transfers dropped into them.
AnovaFiles accepts filesystem paths, not virtual mail attachments.
Clipboard paths are visible to other applications and clipboard managers.

| Command | Behavior |
| --- | --- |
| **Ctrl+N** | Enter a single name, then choose Create file or Create folder. Enter creates a file. |
| **F2** | Rename one selected item. |
| **Ctrl+C**, **Ctrl+X**, **Ctrl+V** | Copy or cut, navigate, then paste. Uses Windows file paths shared with Explorer. |
| **Delete** | Confirm sending the selection to the Windows Recycle Bin. |
| **Shift+Delete** | Review the permanent deletion warning. Only the explicit confirmation deletes. |
| **Enter** or double-click | Enter a folder or open a regular file with its associated application. |

Conflicts offer Replace, Skip, Keep both and Cancel. Apply to all lasts for the
current task. Replace merges existing directories. Decide carefully before
replacing files. The task strip shows progress and a cancel control. Completed
changes remain on disk after a partial failure or cancellation. Close again
after cancellation finishes if the window was busy.

Use local Windows x64 paths. Unsupported links, reparse points and unsupported
recycle targets report errors.

See the [architecture](docs/ARCHITECTURE.md), [roadmap](docs/ROADMAP.md), and
[engineering instructions](AGENTS.md).

## License

See [LICENSE](LICENSE).

## Advanced tools on Windows

Choose **Tools** in the toolbar or press
**Ctrl+Alt+T** in a local file list. The active pane supplies the paths.
Hidden and System start off. Tools skip reparse points, including junctions.
Archive members and network shares cannot be used as local inputs.
With no selection the scope is the current folder. Toggle Current to override a
selection, and Recursive, Hidden and System to change traversal. Hide preserves
the session. Tasks (Ctrl+J) shows the latest status and offers cancellation.
Starting a scan during another scan cancels the older generation.
Use Tab and Shift+Tab to reach controls, Enter to activate and F6 to focus
results. Arrows, Home, End and Page Up/Down move the selection. Enter
previews a file or drills into a storage directory. **Ctrl+C** copies
a digest or path. **Ctrl+A**, then **Ctrl+C**, copies visible rows as text.
This never marks files for removal.

Use **F5** or **Rescan** to repeat the last scan with its original roots
and options. Use the named scan button for a new scope. **Alt+X** cancels
the current tool inside Tools, or the active tool in Tasks when the
file-operation queue is empty. On close, wait for cancellation and close
again. Sort result rows with the By controls and Reverse. Quick Look uses the
existing preview service for a file. Escape returns to results.
Batch Rename retains Ctrl+Alt+R. See [M9 evidence](docs/milestones/M9-REPORT.md).

- **Calculate** streams SHA256 by default. Toggle CRC32, MD5 and SHA1 (legacy),
  SHA512 or BLAKE3 for a single pass. Verify takes a hex digest and one
  algorithm. Manifest takes an absolute manifest path. Choose one algorithm
  for GNU hex followed by two spaces or a space and star. BSD entries such
  as `CRC32 (file.txt) = 352441c2` specify their algorithm. Use UTF-8,
  optional BOM, LF or CRLF, up to 8 MiB and 100,000 lines. Paths are relative to the manifest's
  parent. Duplicate path/algorithm pairs fail. Escaped GNU names are unsupported.
  Absolute names, parent traversal, device names, streams and reparse
  escapes are refused. Malformed lines give diagnostics. Missing, changed,
  unreadable and mismatched files fail verification. Cancelling a calculation
  keeps finished digests and flags unfinished discovered files.
  The selected row shows full details. Copy hash, Copy line and Copy all
  copy digest text or GNU-style lines to the clipboard.
- **Find Duplicates** accepts a blank field or filters such as
  `min=1;max=1048576;ext=txt;include=*.txt;exclude=temp*`. Empty files are included
  by default. Only repeated sizes are hashed. SHA256 buckets are split by
  streaming byte comparisons. Hard-link aliases are listed separately.
  Group savings estimate the allocation of independent files after
  keeping the first copy. Unknown allocation is shown as a question mark.
  Select a verified row to see marking helpers. Keep first,
  newest or oldest marks other independent files. Review marked checks the
  files again. Confirm marked requests Windows recycling. Recycle one has
  separate confirmation. A changed or missing retained copy blocks that pair.
  Cleanup is per file. Space can remain occupied until the Recycle Bin is
  emptied. Success rescans the original scope. Rescan manually after partial
  failures. Use Members, Duplicate bytes and Reclaimable to rank groups,
  Match rows to filter by path, detail or an exact numeric field, and
  Collapse or Expand all to
  control visibility. Expand all before making a bulk decision.
  Exact fields include members=3, size=128, group=1, duplicate=256,
  reclaimable=4096 and modified=134000000000000000 (raw Windows timestamp).
- **Disk Usage** takes a blank field for the current scope or an absolute
  local path. Multiple roots open as a ranked list. Click a tile to
  select, double-click a directory or choose
  Drill to descend, and use Parent to go back. Allocated switches accounting.
  All sizes mixes directory totals and files, so do not sum that view.
  Select a folder in the directory tree or a breadcrumb to navigate.
  Hover a tile for its path, weight and share. Small tiles combine into Other. Folder details include direct
  logical bytes and fractions of the parent and scanned total. Filter matches
  path text. Files, Folders and Extensions rank the whole scan. Logical size
  counts every link name. Allocation is charged to the first ordered name
  per file identity. Sparse and compressed files can occupy much less than
  their logical lengths. Unavailable allocation is marked unknown. Directory
  totals cover the observed subset when access fails. Drive capacity is
  separate from scanned bytes. Metadata, excluded or inaccessible files and
  changes during scanning can leave a gap. Above one million entries, choose
  a smaller scope.
- **Export** takes an absolute new filename ending in .json or
  .csv for the visible results. CSV quotes text fields and prefixes potential
  formulas with an apostrophe. Unsupported native names fail explicitly.
  Other suffixes write completed or matched BSD checksums when the
  output folder contains the inputs. If a report exists, check the path and use Replace output. Changing the
  destination invalidates the confirmation. Clear
  the shared input before switching tools. Copy all has an 8 MiB limit.


### Recovery for advanced tools

Recycling moves the verified object by handle into a random sibling
`.anova-recycle-*` folder before calling Windows Shell. Its Recycle Bin
location therefore refers to that staging folder. To recover, restore to
that folder, verify the file, then move it back to its original parent
under a free name. Long Shell paths are refused. A failed operation
attempts an exclusive rollback. If interrupted, inspect that folder and
the Recycle Bin. Output replacement uses a sibling `.anova-export-*`
backup and exclusive publication. A crash can leave the old file there.
Never delete a recovery folder until all contents have been checked.
