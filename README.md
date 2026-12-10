# AnovaFiles

AnovaFiles is a native Windows file manager built with Rust and GPUI. The M0
shell opens a demo workspace with an editable address, local fixture search,
navigation history, keyboard and mouse selection, and light and dark themes.
See the [M0 report](docs/milestones/M0-REPORT.md) for acceptance status.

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
Run `cargo test -p anova-core --locked` for domain tests without GPUI or a window.
The [Windows workflow](.github/workflows/windows.yml) runs the build and test
commands. The [manual smoke test](docs/milestones/M0-REPORT.md#manual-gui-smoke-test)
covers rendering and native window behavior.

## Workspace

| Crate | Responsibility |
| --- | --- |
| `anova-app` | Native window lifecycle, composition, and structured diagnostics |
| `anova-ui` | GPUI shell, virtualized details list, design tokens, keyboard actions, and worker handoff |
| `anova-core` | Fixture identity and state, navigation history, commands, events, typed errors, and headless tests |

The UI uses [GPUI 0.2.2](https://crates.io/crates/gpui/0.2.2) and
[GPUI Component 0.5.1](https://crates.io/crates/gpui-component/0.5.1) for text
editing and its root view. Both are Apache-2.0 crates. Startup and shutdown
diagnostics use tracing 0.1.44 and tracing-subscriber 0.3.23.

## Demo controls

- Select a location in the sidebar, or press **Ctrl+L**, type `demo:/Pictures`
  (or `Home`, `Desktop`, `Downloads`, `Documents`, or `Pictures`), and press
  **Enter**.
- Press **Ctrl+F** to filter visible demo filenames as you type.
- Press **F6** to focus the file list, **↑/↓** to select an entry, and **Esc** to
  clear selection.
- Press **F5** to refresh the fixture count in the background and
  **Ctrl+Shift+T** to switch themes.

The shell uses a deterministic in-memory fixture. Tab lifecycle, filesystem
browsing, file commands, alternate layouts, devices and network locations are
reserved for later milestones. Windows x64 is the sole M0 validation target.

See the [architecture](docs/ARCHITECTURE.md), [roadmap](docs/ROADMAP.md), and
[engineering instructions](AGENTS.md).

## License

See [LICENSE](LICENSE).
