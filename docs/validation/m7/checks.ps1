# Run in VS 2026 Developer PowerShell from the repository root.
$ErrorActionPreference = "Stop"
git rev-parse HEAD
rustc -Vv
foreach ($command in @(
    "fmt --all -- --check",
    "check --workspace --locked",
    "clippy --workspace --all-targets --locked -- -D warnings",
    "test --workspace --locked",
    "build --workspace --locked",
    "build --workspace --release --locked"
)) {
    $arguments = $command.Split(" ")
    cargo @arguments
    "cargo $command exited $LASTEXITCODE"
    if ($LASTEXITCODE -ne 0) { throw "Failed cargo $command" }
}
