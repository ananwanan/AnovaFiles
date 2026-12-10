# AnovaFiles

A native, high-performance desktop file manager written in Rust and powered by GPUI.

**Status:** Planning / M0. No functional implementation or performance results yet.

## Vision

Combine familiar Explorer workflows with the productivity of Directory Opus and Total Commander: a dense, modern interface, keyboard-first navigation, tabs, dual panes, responsive browsing and safe background file operations.

Windows is the first supported platform; Linux and macOS are planned. The application is local-first, requires no cloud account and does not use Electron, Tauri, HTML or WebView.

## Planned capabilities

- Directory navigation, virtualized details and grid views, sorting, filtering and selection.
- Tabs, dual panes, bookmarks, navigation history and persistent layouts.
- Asynchronous file operations with progress, conflict resolution, cancellation and explicit partial failure reporting.
- Native shell integration, system clipboard, drag and drop, recycle bin, file icons and thumbnails.
- File previews, search, optional Everything integration, archive browsing and extraction.
- Bulk rename, checksums, duplicate detection and disk usage analysis.
- Remote filesystem providers, localization, themes and eventually extensions.

## Technology

Rust (edition 2024), GPUI, a compatible GPUI component library where appropriate, Cargo workspaces, Windows native APIs via windows-rs, and background workers. Resolve and pin the actual dependency versions in M0. See the architecture document for proposed future dependencies.

## Documentation

- [Engineering instructions](AGENTS.md)
- [Architecture and UI design](docs/ARCHITECTURE.md)
- [Development roadmap](docs/ROADMAP.md)
- [M0 implementation prompt](docs/milestones/M0.md)

## Build

Build instructions will be established and verified in M0. The primary development environment is Windows 11 x64, Visual Studio 2026 with C++ build tools and a compatible Rust MSVC toolchain.

## License

See [LICENSE](LICENSE).
