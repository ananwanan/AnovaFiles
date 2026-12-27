# Verify the exact checked-out commit after both push workflows finish.
$ErrorActionPreference = 'Stop'
$sha = git rev-parse HEAD
if ($LASTEXITCODE -or !$sha) { throw 'BLOCKED missing Git revision' }
& "$PSScriptRoot/../m9.9/hosted.ps1"

$repo = 'ananwanan/AnovaFiles'
$rows = gh run list --repo $repo --workflow 'Windows packaging' --event push --commit $sha --json databaseId,headSha,status,conclusion,url
if ($LASTEXITCODE) { throw "BLOCKED querying packaging runs for $sha" }
$run = $rows | ConvertFrom-Json | Where-Object headSha -EQ $sha | Select-Object -First 1
if (!$run) { throw "NOT RUN Windows packaging for $sha" }
if ($run.status -ne 'completed') { throw "Waiting for $sha $($run.url) ($($run.status))" }
if ($run.conclusion -ne 'success') { throw "FAIL $sha $($run.url) ($($run.conclusion))" }

$details = gh run view $run.databaseId --repo $repo --json headSha,jobs
if ($LASTEXITCODE) { throw "BLOCKED reading jobs for $sha" }
$result = $details | ConvertFrom-Json
if ($result.headSha -ne $sha) { throw 'FAIL packaging revision mismatch' }
foreach ($name in 'package','backend') {
    $job = $result.jobs | Where-Object name -EQ $name
    if (@($job).Count -ne 1 -or $job.conclusion -ne 'success') {
        throw "FAIL missing successful $name for $sha $($run.url)"
    }
    Write-Output "PASS $name $sha $($job.url)"
}
if ((git rev-parse HEAD) -ne $sha) { throw 'FAIL checkout changed during verification' }
Write-Output "PASS Windows packaging $sha $($run.url)"
