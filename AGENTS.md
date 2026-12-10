# AnovaFiles — Engineering Instructions

## Scope and workflow

Read README.md, docs/ARCHITECTURE.md, docs/ROADMAP.md and the active milestone before modifying code. Implement only the active milestone unless explicitly requested otherwise. Preserve unrelated changes and the existing LICENSE. Use English for source code, comments, commit messages and repository documentation. Use focused commits; never force-push or bypass checks.

## Non-negotiable architecture

- Rust edition 2024 and native GPUI; no Electron, Tauri, WebView or web frontend.
- Windows x64 MSVC first, with platform-neutral domain models and target-gated native adapters. Do not claim other OS support before testing it.
- Keep GPUI types in presentation/composition layers. File-system and task logic must be testable without a GPU or window.
- Keep disk I/O, network I/O, icon extraction, thumbnail decoding, expensive sorting and indexing off the UI thread. Do not block the UI while waiting on workers.
- Use bounded work queues, cancellation and generation IDs for stale navigation results. Publish batched updates and virtualize large collections; do not render an element for each file.
- Preserve paths as PathBuf/OsString or provider-native identifiers. Never use lossy display strings as file identity. Never treat path normalization as a security boundary.
- Use typed errors with context. No unwrap/expect on recoverable runtime input. Keep unsafe code small, platform-local and justified with SAFETY comments.
- Never follow symlinks or reparse points recursively by default. Handle collisions, permissions, locked files, long paths and partial failures explicitly. No silent overwrites or permanent deletion by default.
- Ensure archive extraction cannot escape its destination; handle untrusted input, size limits and cancellation. Do not implement risky features ahead of their milestone.
- Avoid speculative crates, abstractions and new dependencies. Use verified upstream APIs, compatible GPUI/component versions and a committed Cargo.lock. Do not invent APIs or pin an unverified version.
- Prefer keyboard accessibility, DPI-aware layout, reusable design tokens, clear focus and selection states. UI placeholders must not claim unsupported functions.

## Validation

Run cargo fmt --all -- --check, cargo check --workspace --locked, cargo clippy --workspace --all-targets --locked -- -D warnings, cargo test --workspace --locked and cargo build --workspace --locked when applicable. Validate a native release build and real Windows GUI interaction on the target environment. Keep headless unit tests independent of graphics; report any unavailable platform checks as NOT RUN, with reasons and reproduction steps. Never fabricate results, metrics or screenshots.

Update documentation and milestone acceptance criteria with evidence; distinguish PASS, FAIL, BLOCKED and NOT RUN. If a dependency or platform limitation blocks work, document the actual error, root cause and minimum next step rather than hiding it. No milestone is complete while mandatory acceptance criteria are unverified.
