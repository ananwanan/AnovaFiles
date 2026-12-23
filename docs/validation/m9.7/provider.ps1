# Run on a disposable x64 test desktop with a trusted classic handler already installed.
# Does not install anything. The default is Bandizip's x64 selection handler.
param([Guid]$Handler = '5b69a6b4-393b-459c-8ebb-214237a9e7ac')
$ErrorActionPreference = 'Stop'
if (![Environment]::Is64BitProcess) { throw 'Run in 64-bit PowerShell.' }
$key = Get-Item -LiteralPath "Registry::HKEY_CLASSES_ROOT\CLSID\{$Handler}\InprocServer32"
$dll = Get-Item -LiteralPath ($key.GetValue('').Trim('"'))
"x64 $($dll.Name) $($dll.VersionInfo.FileVersion) {$Handler}"
$original = $env:ANOVA_SHELL_PROBE_CLSID
$failed = @()
try {
    foreach ($mode in @($Handler.ToString(), 'aggregate')) {
        $env:ANOVA_SHELL_PROBE_CLSID = $mode
        "Testing $mode"
        $output = cargo test -p anova-fs --locked --release --lib installed_archive_owner_draw -- --ignored --nocapture --test-threads=1
        $code = $LASTEXITCODE
        $output
        if ($code -ne 0 -or !($output -match 'cycle=16 .*escape=true measured_paint=true') -or
            !($output -match 'test result: ok\. 1 passed')) { $failed += $mode }
    }
} finally {
    $env:ANOVA_SHELL_PROBE_CLSID = $original
}
if ($failed.Count) { throw "Missing real owner-draw evidence for $($failed -join ', ')" }
