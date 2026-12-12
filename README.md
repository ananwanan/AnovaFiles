# AnovaFiles

AnovaFiles is a native Windows file manager built with Rust and GPUI. M2 adds
local file operations to the virtualized browser. See the [M2 report](docs/milestones/M2-REPORT.md)
for acceptance evidence and limits.

## Windows setup

Use Windows 11 x64 with Direct3D 11 support, Git and rustup. In Visual Studio
2026 or Build Tools 2026, install **Desktop development with C++**, the MSVC
x64/x86 build tools, and Windows SDK **10.0.26100.0** or **10.0.28000.0** with
the x64 FXC shader compiler. Open **Developer PowerShell for VS 2026**.

The repository pins Rust **1.100.0**, host **x86_64-pc-windows-msvc**, and the
rustfmt and Clippy components. Cargo uses Rust edition 2024 and the committed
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

## Working with files

Focus the list with **F6**. Use the toolbar or right-click a row for common commands.

| Command | Behavior |
| --- | --- |
| **Ctrl+N** | Enter a single name, then choose Create file or Create folder. Enter creates a file. |
| **F2** | Rename one selected item. |
| **Ctrl+C**, **Ctrl+X**, **Ctrl+V** | Copy or cut, navigate, then paste. The clipboard is private to this window. |
| **Delete** | Confirm sending the selection to the Windows Recycle Bin. |
| **Shift+Delete** | Review the permanent deletion warning. Only the explicit confirmation deletes. |
| **Enter** or double-click | Enter a folder or open a regular file with its associated application. |

Conflicts offer Replace, Skip, Keep both and Cancel. Apply to all lasts for the
current task. Replace merges existing directories. Decide carefully before
replacing files. The task strip shows progress and a cancel control. Completed
changes remain on disk after a partial failure or cancellation. Close again
after cancellation finishes if the window was busy.

Use local Windows x64 paths. Unsupported links, reparse points and unsupported
recycle targets report errors. Tab lifecycle and alternate layouts remain future work.

See the [architecture](docs/ARCHITECTURE.md), [roadmap](docs/ROADMAP.md), and
[engineering instructions](AGENTS.md).

## License

See [LICENSE](LICENSE).
