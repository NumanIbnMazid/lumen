#Requires -Version 5.1
<#
.SYNOPSIS
  Launch the Lumen desktop app in dev mode (Windows counterpart to scripts/start.sh).

.DESCRIPTION
  The Rust host starts the sidecar using, in order:
    1. apps/sidecar/dist/lumen-sidecar/lumen-sidecar.exe  (PyInstaller bundle)
    2. apps/sidecar/.venv/Scripts/python.exe -m lumen_ai.main  (dev venv)

  If LUMEN_SIDECAR_PORT is set, subprocess launch is skipped (external sidecar).

  Usage (from repo root):
    powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\start.ps1

  Or double-click scripts\start.cmd
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

. (Join-Path $PSScriptRoot 'windows-smart-app-control.ps1')

$bundle = Join-Path $Root 'apps/sidecar/dist/lumen-sidecar/lumen-sidecar.exe'
$venvPy = Join-Path $Root 'apps/sidecar/.venv/Scripts/python.exe'

if ($env:LUMEN_SIDECAR_PORT) {
  $hostPart = if ($env:LUMEN_SIDECAR_HOST) { $env:LUMEN_SIDECAR_HOST } else { '127.0.0.1' }
  Write-Host "[lumen] using external sidecar at ${hostPart}:$($env:LUMEN_SIDECAR_PORT)"
} elseif (Test-Path -LiteralPath $bundle) {
  Write-Host "[lumen] sidecar source: bundled binary ($bundle)"
} elseif (Test-Path -LiteralPath $venvPy) {
  Write-Host "[lumen] sidecar source: venv python ($venvPy)"
} else {
  Write-Host @'
[lumen] no sidecar found. Install one of:
  • Dev venv (fast):  pnpm sidecar:install
                      (or: cd apps/sidecar; uv sync --dev)
  • Bundled binary:   see apps/sidecar build scripts
  • External:         set env vars LUMEN_SIDECAR_HOST / LUMEN_SIDECAR_PORT
'@ -ForegroundColor Red
  exit 1
}

$desktopNodeModules = Join-Path $Root 'apps/desktop/node_modules'
if (-not (Test-Path -LiteralPath $desktopNodeModules)) {
  Write-Host '[lumen] installing JS dependencies…'
  pnpm install
}

Push-Location (Join-Path $Root 'apps/desktop')
try {
  pnpm dev
} finally {
  Pop-Location
}
