#Requires -Version 5.1
<#
.SYNOPSIS
  Reset Rust build artifacts after Smart App Control / Defender / sync corruption.

.DESCRIPTION
  "can't find crate for derive_more_impl" on Windows usually means proc-macro DLLs in
  target/deps were blocked or corrupted — not a bug in derive_more source. This script
  removes the local target dir and cached derive_more crates so the next build is clean.

  Run from repo root, then build via scripts\build.cmd or pnpm build (uses with-cargo-env).
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

if (-not $env:CARGO_TARGET_DIR) {
  $base = if ($env:LOCALAPPDATA) { $env:LOCALAPPDATA } else { Join-Path $env:USERPROFILE 'AppData\Local' }
  $env:CARGO_TARGET_DIR = Join-Path $base 'lumen\cargo-target'
}

Write-Host "[repair] CARGO_TARGET_DIR=$($env:CARGO_TARGET_DIR)"

foreach ($path in @(
    $env:CARGO_TARGET_DIR,
    (Join-Path $Root 'apps\desktop\src-tauri\target')
  )) {
  if (Test-Path -LiteralPath $path) {
    Write-Host "[repair] removing $path"
    Remove-Item -LiteralPath $path -Recurse -Force
  }
}

$registry = Join-Path $env:USERPROFILE '.cargo\registry\src'
if (Test-Path -LiteralPath $registry) {
  Get-ChildItem -Path $registry -Directory -Filter 'index.crates.io-*' -ErrorAction SilentlyContinue |
    ForEach-Object {
      Get-ChildItem -Path $_.FullName -Directory -Filter 'derive_more*' -ErrorAction SilentlyContinue |
        ForEach-Object {
          Write-Host "[repair] removing registry cache $($_.FullName)"
          Remove-Item -LiteralPath $_.FullName -Recurse -Force
        }
    }
}

Push-Location (Join-Path $Root 'apps\desktop\src-tauri')
try {
  cargo clean
} finally {
  Pop-Location
}

Write-Host '[repair] done. Rebuild with:  scripts\build.cmd   (or pnpm build from repo root)'
