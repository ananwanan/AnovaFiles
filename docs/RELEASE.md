# Windows release checklist

This branch produces Windows 11 x64 preview candidates. See the
[M10 acceptance record](milestones/M10-REPORT.md) for the actual gate
results and [packaging](PACKAGING.md) for the supported installation paths.
Preparing and validating a candidate does not publish a release.

## Verify a checkout

1. Save the full commit ID from `git rev-parse HEAD`. Inspect
   `git status --short`, the toolchain file and Cargo.lock. Do not mix
   uncommitted source edits into an artifact.
2. Use the x64 Developer PowerShell environment in the README. Run
   `./docs/validation/m7/checks.ps1` for format, locked check, Clippy,
   workspace tests and debug and Release builds. The script stops on
   the first failing command. Investigate ignored native tests separately.
3. Reproduce the [performance workloads](PERFORMANCE.md), including the
   timed desktop trial, the [fault matrix](validation/m10/recovery.txt),
   [operation safety](validation/m10/safety.md), [keyboard and DPI](ACCESSIBILITY.md)
   and [third-party Shell checks](SHELL-INTEGRATION.md). Use disposable
   profiles. Serialise foreground tests and keep Windows scaling stable
   during timing runs. Verify session restore, fixture hashes and cleanup.
   [The owner's M10 decision](milestones/M10.md#owner-decision-2026-12-27)
   defers the three extended stability trials. Do not advertise these
   durations as tested.
4. Use the [package builder](PACKAGING.md#produce-artifacts) in PowerShell
   7.4 or later and verify
   both checksums. Validate clean install, upgrade from the test predecessor,
   launch, uninstall and settings retention in a disposable Windows account.
   The MSI test changes actual per-user installation state. Never use a
   profile containing a production AnovaFiles installation.
5. On the delivered commit, run `./docs/validation/m10/hosted.ps1`.
   It requires a **Windows** push and successful **Windows packaging**
   run for that same commit. Check both the package
   job and the clean backend job. An optional clean interactive desktop
   run is separate from the container backend test. Packaging runs
   automatically for pushes to `feat/m10`. Use manual dispatch elsewhere
   once registered on the default branch and enable the clean backend check.

```powershell
$sha = git rev-parse HEAD
gh run list --event push --commit $sha --json databaseId,workflowName,headSha,status,conclusion,url
gh run view <packaging-run-id> --json headSha,jobs
```

Replace the last placeholder with the matching numeric workflow run ID.
Keep a compact record of exact IDs, results, hardware, SHA-256 values and
any failures under investigation. Keep raw traces, temporary archives,
screenshots with profile paths and signing credentials out of Git.

## Install or upgrade privately

Verify the selected archive or installer against the SHA-256 file shipped
with **that build**. Build timestamps and generated MSI identities can
change hashes. For example, inside the artifact directory run

```powershell
Get-Content ./SHA256SUMS.txt
Get-FileHash -Algorithm SHA256 -Path ./*.zip, ./*.msi
```

For portable use, extract to a new private writable directory, close any
older copy and transfer its entire Data folder while the database is
closed. The installed edition uses a per-user profile and preserves it on
uninstall. Back up the entire profile before a version change. Use separate
profiles for simultaneous instances. If a newer catalog cannot be opened
by an earlier version, keep it intact and use the matching binary or a
fresh profile. See [recovery](RECOVERY.md) for interrupted operations.

The default artifacts are unsigned. Signing is optional and uses credentials
provided outside the repository. The app does not take over Explorer,
add file associations or install third-party Shell extensions. An optional
licensed RAR encoder and Everything remain external. No public release,
tag, installer submission or Linux support follows automatically from
the Windows checks.
