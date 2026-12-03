$ErrorActionPreference = 'Stop'

# Set when the package is built, from the GitHub release and its SHA256SUMS.
$url64 = '__URL64__'
$checksum64 = '__CHECKSUM64__'

# The installer is per user: it installs into the profile of the account
# running it. Under SYSTEM that profile belongs to nobody.
if ([System.Security.Principal.WindowsIdentity]::GetCurrent().IsSystem) {
  throw 'Surjection installs for the current user only, and this is the SYSTEM account. Run choco as the account that will use Surjection (an elevated prompt of that account).'
}

$packageArgs = @{
  packageName    = $env:ChocolateyPackageName
  fileType       = 'exe'
  url64bit       = $url64
  checksum64     = $checksum64
  checksumType64 = 'sha256'
  silentArgs     = '/S'
  validExitCodes = @(0)
  softwareName   = 'Surjection'
}

Install-ChocolateyPackage @packageArgs
