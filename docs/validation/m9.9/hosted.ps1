# Query the Windows push run for this exact checkout after publication.
$ErrorActionPreference = 'Stop'
$sha = git rev-parse HEAD
if ($LASTEXITCODE -or !$sha) { throw "No checkout revision" }
$rows = gh run list --repo ananwanan/AnovaFiles --workflow Windows --event push --commit $sha --json headSha,status,conclusion,url
if ($LASTEXITCODE) { throw "BLOCKED querying Windows CI for $sha" }
$run = $rows | ConvertFrom-Json | Where-Object headSha -EQ $sha | Select-Object -First 1
if (!$run) { throw "NOT RUN for $sha" }
if ($run.status -ne 'completed') { throw "Waiting for $sha $($run.url) ($($run.status))" }
if ($run.conclusion -ne 'success') { throw "FAIL $sha $($run.url) ($($run.conclusion))" }
Write-Output "PASS $sha $($run.url)"
