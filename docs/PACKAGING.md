# Windows x64 packages

The MSI installs one user's application under
`%LOCALAPPDATA%\Programs\AnovaFiles`, adds a Start menu shortcut and
creates an uninstall entry. Use Settings → Apps to remove it. The profile
at `%LOCALAPPDATA%\AnovaFiles` survives upgrade and uninstall. A separately
configured `ANOVA_DATA_DIR` must be an absolute path. Installation leaves
Explorer, file associations and Shell extension registration alone.

Extract the portable ZIP into a private, writable local directory. Run
`AnovaFiles.exe`. This build sets its profile to `Data` beside the executable
before starting any workers. It ignores `ANOVA_DATA_DIR` and never falls back
to the installed profile. Renaming the executable or starting it from another
directory does not switch profiles. Keep the whole Data folder when upgrading.
The session, task history, recovery records, SQLite database and sidecars
can reveal private paths. Keep them off shared media. Before removing a
portable copy, quit the application and back up this directory.

Both builds require Windows 11 x64 and Direct3D 11. The Windows SDK manifest
tool merges the existing GPUI PerMonitorV2 and Common Controls v6 declarations
with asInvoker and longPathAware. OS policy still affects long paths. A
multi-size application icon and version fields are embedded from
[app.rc](../crates/anova-app/app.rc) using the locked embed-resource crate.
The release executable uses the Windows GUI subsystem. Its opt-in console
diagnostic can be read through redirected output.

## Produce artifacts

Use the [repository Windows toolchain](../README.md#windows-setup), PowerShell
7.4 or later, Python 3.11 or later and the .NET SDK. The package builder
requires WiX Toolset 4.0.4. WiX supports native MSI registration, transactional
major upgrades and removal under the current account. No bootstrapper,
machine service or custom installation code is required.

Run from the repository root with a clean checkout. The example installs
only a build tool under the ignored target directory.

~~~powershell
dotnet tool install wix --version 4.0.4 --tool-path ./target/wix
$env:DOTNET_ROLL_FORWARD = 'Major'
& ./packaging/package.ps1 -Wix "$pwd\target\wix\wix.exe" -UpgradeFixture
~~~

The last line identifies a new `target\packaging\<id>\dist`. Distribute
only the two named packages and `SHA256SUMS.txt` in that directory. The
optional `previous-test-only.msi` beside dist uses the same payload but a
lower MSI product version for upgrade testing. It is a test fixture only.
Increase the three-part workspace version for each real upgrade. WiX
generates product and package identities. MSI timestamps, signing and tool
versions can also change file hashes between builds.

For optional signing, pass `-CertificateThumbprint` for a current user's
certificate and `-TimestampServer` for its HTTPS timestamp service. SignTool
signs and verifies the staged executables and the final MSI before checksums
are generated. Keep keys outside the checkout. Unsigned local builds can
trigger Windows trust warnings. A checksum needs a trusted comparison source.

## Dependencies and diagnostics

The package target uses the static MSVC runtime, bundled SQLite with FTS5,
sevenz-rust2 and unrar-rs. Neither a private codec DLL nor an external
archiver ships. The developer build uses the normal Rust target defaults.
The builder checks DLL imports from both final images against an explicit
Windows list. Media Foundation is
[delay loaded](https://learn.microsoft.com/en-us/cpp/build/reference/linker-support-for-delay-loaded-dlls).
The preview worker [loads the system modules](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryexw)
and checks the six required exports before decoding video. Missing modules
or entry points produce a recoverable preview error. This does not guarantee
that a particular codec is available.

[notices.py](../packaging/notices.py) enumerates the locked Windows runtime
tree, groups identical license texts, and includes dedicated attributions
for crates with omitted license files. For example, see upstream
[Blade](https://raw.githubusercontent.com/kvark/blade/88b6c64cd7a32dd933acc4e5266808a07143ce84/LICENSE),
[BLAKE2](https://raw.githubusercontent.com/oconnor663/blake2_simd/47714dc3c424e82213d7f2eb4a833e3843017be5/LICENSE),
[Taffy](https://raw.githubusercontent.com/DioxusLabs/taffy/599b1b7d7410d97e13bafc4c01fbe6d7a9cf060a/LICENSE.md),
[tree-sitter](https://raw.githubusercontent.com/tree-sitter/tree-sitter/da6fe9beb4f7f67beb75914ca8e0d48ae48d6406/LICENSE)
and [tree-sitter-json](https://raw.githubusercontent.com/tree-sitter/tree-sitter-json/ee35a6ebefcef0c5c416c0d1ccec7370cfca5a24/LICENSE).
Review notices whenever dependencies change. Both packages include the
original project license, Rust library copyright file, [full unrar-rs
terms](licenses/unrar-rs.txt) and usage instructions.

~~~powershell
& ./AnovaFiles.exe --check-runtime sample.7z sample.rar | Out-String
~~~

This opens an in-memory SQLite database and executes a trigram query.
It prints the selected index location without opening or creating that index.
For each supplied file it opens the catalog and reads the first regular
member through the bounded preview path, then prints its length and CRC32.
Use trusted inputs up to the [preview limits](ARCHIVES.md). The diagnostic
is read-only. It does not verify all members or authenticate archives.

## Acceptance

The [validation record](validation/m10/package.txt) distinguishes the
clean Windows Server runtime check from interactive Windows 11 trials.

On a disposable, unlocked x64 Windows 11 desktop with no previous AnovaFiles
installation, supply the actual distribution directory from the build.
The verifier needs only Windows PowerShell 5.1 and the files in the
validation bundle. It uses a temporary profile and the default per-user MSI destination.
It refuses an existing installation, registry marker or Start menu shortcut.
The previous version and the candidate are registered for this user during
the test and removed afterwards. Interrupted tests may leave an installation.
Use Settings → Apps to remove the test instance before repeating.

~~~powershell
$dist = (Get-ChildItem ./target/packaging/*/dist -Directory |
    Where-Object { Test-Path "$($_.FullName)\SHA256SUMS.txt" } |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
powershell.exe -NoProfile -File docs/validation/m10/package.ps1 -Dist $dist -Install -Gui
cargo test --locked -p anova-fs --lib windows::media::libraries -- --include-ignored
~~~

Run the Cargo command on the development host. To test on a separate
machine, copy `dist`, `previous-test-only.msi` and the three files
`package.ps1`, `archives.json` and `fixture-license.txt` from
[validation](validation/m10/) into a new directory. At that location run
`powershell.exe -NoProfile -File .\package.ps1 -Dist .\dist -Install -Gui`.
The verifier checks hashes, runtime initialization, both stored member CRCs,
the six-file payload, version metadata, profile selection, window response,
session and SQLite writes, upgrade, uninstall and settings retention.

The [packaging workflow](../.github/workflows/windows-packaging.yml) runs
on pushes to feat/m10 and by manual dispatch. Its separate headless job
uses the [Windows Server 2025 base image](https://learn.microsoft.com/en-us/virtualization/windowscontainers/manage-containers/container-base-images)
with networking disabled. The optional `clean_desktop` input needs a
dedicated ephemeral, interactive Windows 11 runner labelled `windows-clean`.
Use a trusted branch and discard that runner after the test. Hosted build
hosts and containers cannot establish clean Windows desktop behavior.
