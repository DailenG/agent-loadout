# Generates a frozen data folder fixture with a released CLI (M56): `loadout`
# up to 1.0.x (the product was called Loadout), `surject` from 1.1.0.
#
# Usage (Windows, PowerShell 7):
#   pwsh -NoProfile -File generate.ps1 -Cli <path to surject.exe or loadout.exe> -Version 1.1.0
#
# Build the CLI from the release tag first (see README.md). The script runs
# the CLI against a throwaway profile mapped to a free drive letter with
# `subst`, so every absolute path the CLI writes (including the ones inside
# git objects) is `<drive>:\...` and names nothing of this machine. It then
# copies the result to v<Version>/ next to this script, scrubbed:
#   - `<drive>:\` and `<drive>:/` become `@ROOT@\` and `@ROOT@/` in every
#     text file (tests put their temp folder back);
#   - the store's `.git` becomes `dot-git`, so the outer repository keeps it
#     as plain files (tests rename it back);
#   - `state/surjection.lock` (`state/loadout.lock` up to 1.0.x) is dropped.
# It never touches the real profile, the real data folder or a keyring.

param(
    [Parameter(Mandatory = $true)][string]$Cli,
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Out = ''
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ($Out -eq '') {
    $Out = Join-Path $PSScriptRoot "v$Version"
}
$Cli = (Resolve-Path $Cli).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ('surjection-fixture-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null

$letters = 'L', 'M', 'N', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'Y', 'Z'
$drive = $letters | Where-Object { -not (Test-Path "$($_):\") } | Select-Object -First 1
if ($null -eq $drive) {
    throw 'no free drive letter for subst'
}
subst "$($drive):" $work
if ($LASTEXITCODE -ne 0) {
    throw "subst $($drive): failed"
}
$root = "$($drive):"

function Invoke-Cli {
    param([string[]]$Arguments, [int[]]$Allowed = @(0))
    Write-Host "cli $($Arguments -join ' ')"
    & $Cli @Arguments
    if ($Allowed -notcontains $LASTEXITCODE) {
        throw "cli $($Arguments -join ' ') exited $LASTEXITCODE"
    }
}

$saved = @{}
foreach ($name in 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'SURJECTION_HOME', 'LOADOUT_HOME', 'COMPUTERNAME', 'DEMO_TOKEN') {
    $saved[$name] = [Environment]::GetEnvironmentVariable($name)
}

try {
    $profileDir = "$root\profile"
    $env:USERPROFILE = $profileDir
    $env:LOCALAPPDATA = "$profileDir\AppData\Local"
    $env:APPDATA = "$profileDir\AppData\Roaming"
    $env:SURJECTION_HOME = "$root\home"
    $env:LOADOUT_HOME = "$root\home"
    $env:COMPUTERNAME = 'fixture-host'
    $env:DEMO_TOKEN = 'fixture-value-not-a-secret'
    foreach ($dir in $env:LOCALAPPDATA, $env:APPDATA, "$profileDir\.claude\skills\demo", "$profileDir\.cursor", "$root\project", "$root\remote") {
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
    }
    # Claude Code and Cursor are detected by their folders.
    Set-Content -Path "$profileDir\.claude.json" -Value '{}' -Encoding ascii -NoNewline
    $skill = "---`nname: demo`ndescription: A demo skill for the M56 fixture.`n---`n`n# Demo`n`nSays hello.`n"
    Set-Content -Path "$profileDir\.claude\skills\demo\SKILL.md" -Value $skill -Encoding ascii -NoNewline

    Invoke-Cli 'server', 'add', 'everything', '--client', 'claude-code', '--client', 'cursor', '--tag', 'demo', '--', 'npx', '-y', '@modelcontextprotocol/server-everything'
    Invoke-Cli 'server', 'add', 'remote-api', '--url', 'https://mcp.example.com/mcp', '--client', 'claude-code'
    Invoke-Cli 'secrets', 'set', 'DEMO_TOKEN', '--ref', 'env:DEMO_TOKEN'
    Invoke-Cli 'server', 'add', 'with-secret', '--client', 'claude-code', '--env', 'DEMO_TOKEN=${secret:DEMO_TOKEN}', '--', 'npx', '-y', 'demo-server'
    Invoke-Cli 'skills', 'import', 'claude-code', 'demo'
    # The imported folder stays as it was; enabling writes the store copy in its place.
    Remove-Item -Recurse -Force "$profileDir\.claude\skills\demo"
    Invoke-Cli 'skills', 'enable', 'demo', '--client', 'claude-code', '--copy'
    Invoke-Cli 'project', 'init', "$root\project", '--name', 'Fixture project'
    Invoke-Cli 'project', 'trust', "$root\project"
    Invoke-Cli 'remote', 'add', 'folder', 'backup', "$root\remote"
    Invoke-Cli 'apply', '--on-conflict', 'overwrite'
    Invoke-Cli 'remote', 'push'
    Invoke-Cli 'status' -Allowed 0, 3
    Invoke-Cli 'history'
}
finally {
    foreach ($name in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($name, $saved[$name])
    }
    subst "$($drive):" /D | Out-Null
}

$links = Get-ChildItem -Path $work -Recurse -Force -Attributes ReparsePoint -ErrorAction SilentlyContinue
if ($links) {
    throw "the fixture holds links, which git cannot keep: $($links.FullName -join ', ')"
}

foreach ($name in 'surjection.lock', 'loadout.lock') {
    $lock = Join-Path $work "home\state\$name"
    if (Test-Path $lock) {
        Remove-Item -Force $lock
    }
}
Rename-Item -Path (Join-Path $work 'home\store\.git') -NewName 'dot-git'

# Text files only: git objects are compressed and keep `<drive>:\`.
$utf8 = New-Object System.Text.UTF8Encoding($false, $true)
foreach ($file in Get-ChildItem -Path $work -Recurse -Force -File) {
    $bytes = [IO.File]::ReadAllBytes($file.FullName)
    if ($bytes -contains 0) {
        continue
    }
    try {
        $text = $utf8.GetString($bytes)
    }
    catch {
        continue
    }
    $scrubbed = $text.Replace("$($drive):\", '@ROOT@\').Replace("$($drive):/", '@ROOT@/')
    if ($scrubbed -ne $text) {
        [IO.File]::WriteAllBytes($file.FullName, $utf8.GetBytes($scrubbed))
    }
}

if (Test-Path $Out) {
    Remove-Item -Recurse -Force $Out
}
Copy-Item -Recurse -Force -Path $work -Destination $Out
Remove-Item -Recurse -Force $work

Write-Host "wrote $Out (drive $($drive): was the root)"
