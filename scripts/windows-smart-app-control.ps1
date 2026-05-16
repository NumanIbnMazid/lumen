#Requires -Version 5.1
<#
.SYNOPSIS
  Returns $true when Windows Smart App Control appears to be enforcing blocks.

.NOTES
  SAC blocks unsigned binaries (including Rust proc-macro DLLs under target/).
  The supported product path is Authenticode-signed installers from CI, not local
  `cargo build` on SAC-enforced machines. See docs/07-DEVELOPMENT.md §1.1.
#>
Set-StrictMode -Version Latest

function Test-SmartAppControlEnforced {
  try {
    $key = 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy'
    if (-not (Test-Path -LiteralPath $key)) {
      return $false
    }
    $state = (Get-ItemProperty -LiteralPath $key -ErrorAction Stop).VerifiedAndReputablePolicyState
    # 0 = Off, 1 = Evaluation, 2 = On (enforcement)
    return $state -eq 2
  } catch {
    return $false
  }
}

if ($MyInvocation.InvocationName -ne '.') {
  if (Test-SmartAppControlEnforced) {
    Write-Host @'
[lumen] Smart App Control is ON. Local Rust builds (tauri build / first tauri dev compile)
       may fail when Defender blocks unsigned proc-macro DLLs (e.g. derive_more_impl).

       Supported options (no Defender exclusions required):
         • Ship / test installers from GitHub Release (Authenticode-signed when CI secrets are set)
         • Run: pnpm build          (frontend + docs only — no cargo)
         • Develop on macOS/Linux, or use workflow_dispatch release artifacts on Windows
         • Local installer only with a code-signing certificate (see docs/07-DEVELOPMENT.md §1.1)

'@ -ForegroundColor Yellow
  }
}
