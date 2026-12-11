# AnovaFiles

AnovaFiles is a native Windows file manager built with Rust and GPUI. M1
provides read-only browsing of local folders and drives with a virtualized
details view. See the [M1 report](docs/milestones/M1-REPORT.md) for acceptance.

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

File mutations, launching files, tab lifecycle, alternate layouts and network
providers are outside M1. Windows x64 is the validation target.

See the [architecture](docs/ARCHITECTURE.md), [roadmap](docs/ROADMAP.md), and
[engineering instructions](AGENTS.md).

## License

See [LICENSE](LICENSE).
