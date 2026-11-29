#Requires -Version 5.1
<#
.SYNOPSIS
  Authenticode-sign Windows installer artifacts (NSIS setup.exe, WiX .msi, main .exe).

.DESCRIPTION
  Used in release CI when repository secrets are configured. End users trust signed
  installers via Smart App Control / SmartScreen without disabling Defender.

  Required secrets (GitHub Actions):
    WINDOWS_CODESIGN_PFX_BASE64  - base64-encoded .pfx
    WINDOWS_CODESIGN_PASSWORD    - PFX password

  Optional:
    WINDOWS_CODESIGN_TIMESTAMP_URL (default http://timestamp.digicert.com)

  Local signing (same env vars) after `pnpm desktop:personal build`:
    $env:WINDOWS_CODESIGN_PFX_BASE64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes('cert.pfx'))
    $env:WINDOWS_CODESIGN_PASSWORD = '...'
    pwsh -File scripts/sign-windows-installers.ps1 -BundleRoot apps/desktop/src-tauri/target/aarch64-pc-windows-msvc/release/bundle
#>
param(
  [Parameter(Mandatory = $true)]
  [string] $BundleRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not $env:WINDOWS_CODESIGN_PFX_BASE64) {
  Write-Host '[sign] WINDOWS_CODESIGN_PFX_BASE64 not set; skipping Authenticode signing.'
  exit 0
}
if (-not $env:WINDOWS_CODESIGN_PASSWORD) {
  Write-Error '[sign] WINDOWS_CODESIGN_PASSWORD is required when PFX is set.'
}

$tsUrl = if ($env:WINDOWS_CODESIGN_TIMESTAMP_URL) {
  $env:WINDOWS_CODESIGN_TIMESTAMP_URL
} else {
  'http://timestamp.digicert.com'
}

$signtool = Get-Command signtool.exe -CommandType Application -ErrorAction SilentlyContinue
$signtoolPath = if ($signtool) {
  $signtool.Path
} else {
  $kits = "${env:ProgramFiles(x86)}\Windows Kits\10\bin"
  if (Test-Path $kits) {
    Get-ChildItem -Path $kits -Recurse -Filter signtool.exe -File -ErrorAction SilentlyContinue |
      Where-Object { $_.FullName -match '\\x64\\signtool\.exe$' } |
      Sort-Object FullName -Descending |
      Select-Object -First 1 -ExpandProperty FullName
  }
}
if (-not $signtoolPath) {
  Write-Error '[sign] signtool.exe not found. Install Windows SDK (Signing Tools for Windows).'
}

$pfxBytes = [Convert]::FromBase64String($env:WINDOWS_CODESIGN_PFX_BASE64)
$pfxPath = Join-Path $env:TEMP "lumen-codesign-$([Guid]::NewGuid().ToString('n')).pfx"
[IO.File]::WriteAllBytes($pfxPath, $pfxBytes)

try {
  $secure = ConvertTo-SecureString $env:WINDOWS_CODESIGN_PASSWORD -AsPlainText -Force
  Import-PfxCertificate -FilePath $pfxPath -CertStoreLocation Cert:\CurrentUser\My -Password $secure | Out-Null

  if (-not (Test-Path -LiteralPath $BundleRoot)) {
    Write-Error "[sign] bundle root not found: $BundleRoot"
  }

  $patterns = @('*.exe', '*.msi')
  $files = foreach ($pat in $patterns) {
    Get-ChildItem -Path $BundleRoot -Recurse -Filter $pat -File -ErrorAction SilentlyContinue
  }
  if (-not $files) {
    Write-Error "[sign] no .exe/.msi under $BundleRoot"
  }

  foreach ($f in $files) {
    Write-Host "[sign] $($f.FullName)"
    & $signtoolPath `
      sign /fd SHA256 /td SHA256 /tr $tsUrl /f $pfxPath /p $env:WINDOWS_CODESIGN_PASSWORD `
      $f.FullName
    if ($LASTEXITCODE -ne 0) {
      Write-Error "signtool failed for $($f.FullName) (exit $LASTEXITCODE)"
    }
    & $signtoolPath verify /pa $f.FullName
    if ($LASTEXITCODE -ne 0) {
      Write-Error "signtool could not verify $($f.FullName) (exit $LASTEXITCODE)"
    }
  }
  Write-Host '[sign] done.'
} finally {
  Remove-Item -LiteralPath $pfxPath -Force -ErrorAction SilentlyContinue
}
