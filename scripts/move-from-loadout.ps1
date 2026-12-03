<#
.SYNOPSIS
  Moves a Windows machine from Loadout 1.0.x to Surjection.

.DESCRIPTION
  Loadout is now Surjection. This script checks what this machine has and
  then does only what is missing:

  1. Installs the latest Surjection release when it is not installed yet
     (or older than the latest). The installer is downloaded from GitHub,
     checked against the release's SHA256SUMS and its code signature, then
     run in passive mode. The installer removes the old Loadout program
     (never its data) and runs `surject migrate loadout`, which moves the
     data folder, repoints client entries and swaps the agent skill.
  2. Runs `surject migrate loadout` itself when Surjection is installed but
     the Loadout data has not moved yet (for example a LOADOUT_HOME folder,
     or a migration that could not finish).
  3. Replaces a `loadout` command installed with `cargo install
     agent-loadout` by the final agent-loadout release, which forwards to
     `surject` (only when cargo is present; skip with -SkipCargo).

  It then prints `surject --version`, the migration status and
  `surject doctor`. Running it again changes nothing.

  Nothing is sent anywhere except the GitHub downloads. No data is
  deleted.

.PARAMETER DryRun
  Show what would be done and change nothing.

.PARAMETER Yes
  Do not ask before making changes.

.PARAMETER SkipCargo
  Leave a cargo-installed `loadout` alone.

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy RemoteSigned -File .\move-from-loadout.ps1 -DryRun
  powershell -NoProfile -ExecutionPolicy RemoteSigned -File .\move-from-loadout.ps1
  pwsh -NoProfile -File .\move-from-loadout.ps1 -Yes

  Download the signed copy from https://surject.dev/move-from-loadout.ps1
  (the latest release's asset); RemoteSigned asks once whether to run
  software from this publisher.
#>
[CmdletBinding()]
param(
    [switch]$DryRun,
    [switch]$Yes,
    [switch]$SkipCargo
)

Set-StrictMode -Version 3
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Repo = 'DailenG/surjection'
$Signer = 'CN=Richard Dailen Gunter'
$LocalAppData = [Environment]::GetFolderPath('LocalApplicationData')
$UninstallRoot = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'

function Step($text) { Write-Host "==> $text" -ForegroundColor Cyan }
function Note($text) { Write-Host "    $text" }
function Warn($text) { Write-Host "    $text" -ForegroundColor Yellow }

function Get-InstallDir($name) {
    $key = Join-Path $UninstallRoot $name
    if (-not (Test-Path $key)) { return $null }
    $props = Get-ItemProperty $key
    if ($props.PSObject.Properties.Name -contains 'InstallLocation' -and $props.InstallLocation) {
        return $props.InstallLocation.Trim('"').TrimEnd('\')
    }
    return (Join-Path $LocalAppData "Programs\$name")
}

function Find-Surject {
    $dir = Get-InstallDir 'Surjection'
    if ($dir) {
        $exe = Join-Path $dir 'surject.exe'
        if (Test-Path $exe) { return $exe }
    }
    $cmd = Get-Command surject -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

function Get-SurjectVersion($exe) {
    if (-not $exe) { return $null }
    $out = (& $exe --version 2>$null | Out-String).Trim()
    if ($out -match '(\d+\.\d+\.\d+)') { return [version]$Matches[1] }
    return $null
}

function Test-LegacyData {
    # The old default data folder, still a real folder (not the link the
    # migration leaves behind), or a LOADOUT_HOME folder.
    $old = Join-Path $LocalAppData 'Loadout'
    $item = Get-Item -LiteralPath $old -Force -ErrorAction SilentlyContinue
    if ($item -and -not $item.LinkType) { return $old }
    if ($env:LOADOUT_HOME -and -not $env:SURJECTION_HOME) { return $env:LOADOUT_HOME }
    return $null
}

function Confirm-Change($what) {
    if ($DryRun) { Note "dry run: would $what"; return $false }
    if ($Yes) { return $true }
    $answer = Read-Host "    $what? [Y/n]"
    return ($answer -eq '' -or $answer -match '^[Yy]')
}

# Windows PowerShell 5.1 defaults to old TLS versions.
if ($PSVersionTable.PSVersion.Major -lt 6) {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
}

# ---------------------------------------------------------------- survey
Step 'Checking this machine'
$loadoutDir = Get-InstallDir 'Loadout'
$surject = Find-Surject
$installed = Get-SurjectVersion $surject
$legacyData = Test-LegacyData
$running = @(Get-Process -Name 'agent-loadout-app' -ErrorAction SilentlyContinue)

Note ('Loadout program:      ' + $(if ($loadoutDir) { $loadoutDir } else { 'not installed' }))
Note ('Surjection:           ' + $(if ($installed) { "$installed ($surject)" } else { 'not installed' }))
Note ('Loadout data to move: ' + $(if ($legacyData) { $legacyData } else { 'none' }))
if ($running.Count -gt 0) { Warn 'The Loadout app is running; the installer closes it.' }

$latest = $null
try {
    $release = Invoke-RestMethod -UseBasicParsing -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ 'User-Agent' = 'move-from-loadout' }
    $latest = [version]($release.tag_name.TrimStart('v'))
    Note "Latest release:       $latest"
} catch {
    Warn "Could not read the latest release from GitHub: $($_.Exception.Message)"
}

# ---------------------------------------------------------------- install
$needInstall = $latest -and ((-not $installed) -or ($installed -lt $latest))
if ($needInstall) {
    Step "Install Surjection $latest"
    if (Confirm-Change "download and install Surjection $latest") {
        $asset = $release.assets | Where-Object { $_.name -match '^Surjection_.*_x64-setup\.exe$' } | Select-Object -First 1
        $sums = $release.assets | Where-Object { $_.name -eq 'SHA256SUMS' } | Select-Object -First 1
        if (-not $asset -or -not $sums) { throw 'The latest release has no Windows installer or SHA256SUMS.' }
        $work = Join-Path ([IO.Path]::GetTempPath()) ('surjection-' + [guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $work | Out-Null
        try {
            $exe = Join-Path $work $asset.name
            Invoke-WebRequest -UseBasicParsing -Uri $asset.browser_download_url -OutFile $exe
            $sumText = (Invoke-WebRequest -UseBasicParsing -Uri $sums.browser_download_url).Content
            if ($sumText -is [byte[]]) { $sumText = [Text.Encoding]::UTF8.GetString($sumText) }
            $expected = ($sumText -split "`n" | Where-Object { $_ -match [regex]::Escape($asset.name) } | Select-Object -First 1) -replace '\s.*$', ''
            $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash.ToLowerInvariant()
            if (-not $expected -or $actual -ne $expected.ToLowerInvariant()) { throw "Checksum mismatch for $($asset.name)." }
            Note 'Checksum OK.'
            $sig = Get-AuthenticodeSignature -LiteralPath $exe
            $subject = if ($sig.SignerCertificate) { $sig.SignerCertificate.Subject } else { 'no signer' }
            if ($sig.Status -ne 'Valid' -or -not $subject.StartsWith($Signer)) {
                throw "The installer's signature is not valid ($($sig.Status), $subject)."
            }
            Note 'Signature OK.'
            $p = Start-Process -FilePath $exe -ArgumentList '/P' -PassThru -Wait
            if ($p.ExitCode -ne 0) { throw "The installer exited with $($p.ExitCode)." }
            Note 'Installed.'
        } finally {
            Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
        }
        $surject = Find-Surject
        $installed = Get-SurjectVersion $surject
        $legacyData = Test-LegacyData
    }
} elseif ($installed) {
    Step "Surjection $installed is installed and up to date"
}

# ---------------------------------------------------------------- migrate
if ($surject) {
    $plan = (& $surject migrate loadout --dry-run 2>&1 | Out-String).Trim()
    $pending = $plan -split "`n" | Where-Object { $_ -match 'migration,' -and $_ -notmatch 'not needed' }
    if ($pending) {
        Step 'Move the remaining Loadout setup'
        $pending | ForEach-Object { Note $_.Trim() }
        if (Confirm-Change 'run surject migrate loadout') {
            & $surject migrate loadout
            if ($LASTEXITCODE -ne 0) { Warn "surject migrate loadout exited with $LASTEXITCODE; see the lines above." }
        }
    } else {
        Step 'Loadout setup: nothing left to move'
    }
} elseif (-not $DryRun) {
    Warn 'Surjection is not installed, so nothing was moved.'
}

# ---------------------------------------------------------------- cargo
if (-not $SkipCargo) {
    $cargo = Get-Command cargo -ErrorAction SilentlyContinue
    if ($cargo) {
        $list = (& cargo install --list 2>$null | Out-String)
        if ($list -match '(?m)^agent-loadout v(\d+\.\d+\.\d+)') {
            $cargoVersion = [version]$Matches[1]
            if ($cargoVersion -lt [version]'1.1.0') {
                Step "cargo: agent-loadout $cargoVersion installs the old loadout command"
                # Only the 1.1.0 release forwards to surject; never reinstall an older one.
                $published = $null
                try {
                    $crate = Invoke-RestMethod -UseBasicParsing -Uri 'https://crates.io/api/v1/crates/agent-loadout' -Headers @{ 'User-Agent' = 'move-from-loadout (github.com/DailenG/surjection)' }
                    $published = [version]$crate.crate.max_stable_version
                } catch {
                    Warn "Could not read crates.io: $($_.Exception.Message)"
                }
                if ($published -and $published -ge [version]'1.1.0') {
                    Note 'The final agent-loadout (1.1.0) only forwards loadout to surject.'
                    if (Confirm-Change "cargo install agent-loadout --version $published --force") {
                        & cargo install agent-loadout --version "$published" --force
                    }
                } else {
                    Warn 'The forwarding agent-loadout release is not on crates.io yet; left as it is.'
                    Note 'Surjection installs its own loadout command; `cargo uninstall agent-loadout` removes the old one.'
                }
            }
        }
    }
}

# ---------------------------------------------------------------- report
Step 'Result'
if ($surject) {
    Note ((& $surject --version 2>&1 | Out-String).Trim())
    (& $surject migrate loadout --dry-run 2>&1 | Out-String).Trim() -split "`n" | ForEach-Object { Note $_.Trim() }
    $doctor = (& $surject doctor 2>&1 | Out-String).Trim()
    Note "doctor: $doctor"
}
$left = Get-InstallDir 'Loadout'
if ($left) { Warn "A Loadout uninstall entry is still present: $left" }
if ($DryRun) { Note 'Dry run: nothing was changed.' }
