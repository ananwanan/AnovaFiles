param([Parameter(Mandatory)][string]$FixtureRoot)
$ErrorActionPreference = 'Stop'
if (Test-Path -LiteralPath $FixtureRoot) { throw 'Choose an unused fixture directory' }
$root = (New-Item -ItemType Directory -Path $FixtureRoot).FullName
foreach ($n in 1000,10000,100000,1000000) {
    $dir = (New-Item -ItemType Directory -Path (Join-Path $root $n)).FullName
    New-Item -ItemType Directory -Path (Join-Path $dir 'Child') | Out-Null
    for ($i = 0; $i -lt $n; $i++) {
        [IO.File]::Open((Join-Path $dir ('file{0:D7}.txt' -f $i)), [IO.FileMode]::CreateNew).Dispose()
    }
    $env:ANOVA_STRESS_FIXTURE = $dir
    $env:ANOVA_STRESS_ENTRIES = "$n"
    cargo test -p anova-fs --release --locked --test local paired_directory_stress -- --ignored --nocapture
    if ($LASTEXITCODE) { throw "Stress run failed at $n" }
}
