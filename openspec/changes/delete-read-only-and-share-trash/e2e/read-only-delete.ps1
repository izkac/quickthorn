# Product loop for delete-read-only-and-share-trash (Windows, real files).
# 1. One-shot `delete --yes` keeps a read-only file and says so; `--delete-read-only` removes it.
# 2. A workspace `file.delete_permanent` of a folder with read-only files parks on the read-only
#    question; `queue resolve-read-only --decision delete --all` removes everything.
# Prints READONLY-LOOP-OK only after every assertion holds.
$ErrorActionPreference = 'Stop'
$worktree = (Resolve-Path "$PSScriptRoot/../../../..").Path
$cli = Join-Path $worktree 'target/debug/quickthorn-cli.exe'
if (-not (Test-Path $cli)) { throw "missing $cli (run the build-cli step first)" }

$demo = Join-Path $env:TEMP ('quickthorn-readonly-e2e-' + [guid]::NewGuid().ToString('N'))
$root = Join-Path $demo 'root'
$stores = Join-Path $demo 'stores'
$queue = Join-Path $demo 'queue'
New-Item -ItemType Directory -Path "$root/one", "$root/ro-folder", $stores, $queue | Out-Null
$env:QUICKTHORN_SETTINGS_FILE = Join-Path $stores 'settings.toml'

function New-File([string]$path, [bool]$readOnly) {
    Set-Content -LiteralPath $path -Value 'made-up content' -Encoding UTF8
    (Get-Item -LiteralPath $path).IsReadOnly = $readOnly
}
function Assert-That([bool]$condition, [string]$what) {
    if (-not $condition) { throw "FAILED: $what" }
}

try {
    New-File "$root/one/keep.txt" $true
    New-File "$root/ro-folder/a.txt" $true
    New-File "$root/ro-folder/b.txt" $true
    New-File "$root/ro-folder/c.txt" $false

    # 1. One-shot delete without the flag keeps the read-only file and reports it.
    $out = & $cli delete "$root/one" --recursive --yes 2>&1 | Out-String
    Assert-That ($LASTEXITCODE -ne 0) "delete without --delete-read-only exits non-zero"
    Assert-That (Test-Path -LiteralPath "$root/one/keep.txt") "the read-only file is kept"
    Assert-That ($out -match 'read-only') "the report names the item as read-only: $out"

    & $cli delete "$root/one" --recursive --yes --delete-read-only | Out-Null
    Assert-That ($LASTEXITCODE -eq 0) "delete --delete-read-only exits zero"
    Assert-That (-not (Test-Path -LiteralPath "$root/one")) "--delete-read-only removes the folder"

    # 2. An interactive delete parks on the read-only question.
    $script = @'
exec select.pattern {"pattern":"ro-folder"}
exec file.delete_permanent {"confirmed":true}
query-api "Jobs"
quit
'@
    $out = $script | & $cli workspace --root $root --queue $queue --no-auto-reconnect `
        --session-store "$stores/session.toml" --settings-store "$stores/settings.toml" `
        --hotlist-store "$stores/hotlist.toml" --connections-store "$stores/connections.toml" 2>&1 | Out-String
    Assert-That ($LASTEXITCODE -eq 0) "workspace script exits zero: $out"
    $jobsLine = ($out -split "`r?`n" | Where-Object { $_ -like 'result: {"Jobs"*' } | Select-Object -Last 1)
    Assert-That ($null -ne $jobsLine) "workspace answered the Jobs query: $out"
    $jobs = ($jobsLine.Substring('result: '.Length) | ConvertFrom-Json).Jobs
    $parked = @($jobs | Where-Object { $_.state -eq 'AwaitingDecision' -and $_.decisions.ReadOnly })
    Assert-That ($parked.Count -eq 1) "exactly one job is parked on a read-only question: $jobsLine"
    $job = $parked[0].id
    Assert-That (Test-Path -LiteralPath "$root/ro-folder") "nothing read-only is removed before the answer"

    $shown = & $cli queue show $job --queue $queue 2>&1 | Out-String
    Assert-That ($shown -match 'read_only path=') "queue show prints the read-only question: $shown"

    & $cli queue resolve-read-only $job --decision delete --all --queue $queue | Out-Null
    Assert-That ($LASTEXITCODE -eq 0) "resolve-read-only --decision delete --all exits zero"
    Assert-That (-not (Test-Path -LiteralPath "$root/ro-folder")) "the folder and its read-only files are gone"

    Write-Output 'READONLY-LOOP-OK'
}
finally {
    Remove-Item Env:QUICKTHORN_SETTINGS_FILE -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $demo) {
        Get-ChildItem -LiteralPath $demo -Recurse -Force -File | ForEach-Object { $_.IsReadOnly = $false }
        Remove-Item -LiteralPath $demo -Recurse -Force
    }
}
