#Requires -Version 5.1
<#
.SYNOPSIS
  Launch the Lumen desktop app in dev mode (Windows counterpart to scripts/start.sh).

.DESCRIPTION
  Lumen is a pure Rust + TypeScript Tauri app. Live transcription,
  diarization, and summarization all run through Speechmatics / AssemblyAI
  APIs directly from the Rust host — there is no Python sidecar.

  Usage (from repo root):
    powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\start.ps1

  Or double-click scripts\start.cmd
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

. (Join-Path $PSScriptRoot 'windows-smart-app-control.ps1')

$desktopNodeModules = Join-Path $Root 'apps/desktop/node_modules'
if (-not (Test-Path -LiteralPath $desktopNodeModules)) {
  Write-Host '[lumen] installing JS dependencies…'
  pnpm install --frozen-lockfile
  if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

pnpm start
exit $LASTEXITCODE
