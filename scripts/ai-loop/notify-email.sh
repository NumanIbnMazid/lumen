#!/usr/bin/env bash
# Independent notification fallback for the AI loop (satisfies finding A2).
#
# WHY THIS EXISTS: the loop's WhatsApp channel routes through the same OpenClaw
# gateway that also runs the executor. If that gateway dies, the loop can't run
# AND can't tell you it can't run. This fallback is a SEPARATE process that does
# not depend on the gateway, so a gateway-down blocker can still reach you.
#
# CONTRACT (matches lib/notify.mjs sendEmail): args = "$1" recipient, "$2"
# subject; body arrives on stdin.
#
# BEHAVIOR:
#   1. ALWAYS append the alert to a local, gitignored log (a guaranteed
#      independent record, even if real email fails).
#   2. If `msmtp` is installed, ALSO send a real email via Gmail SMTP using
#      ~/.msmtprc (the app password is read from the macOS Keychain — no secret
#      lives in any file). One-time setup: see AUTOMATION.md section 6.
# To swap providers, change only the SEND step below (e.g. curl to Resend).
set -euo pipefail

TO="${1:-numanibnmazid@gmail.com}"
SUBJECT="${2:-[Lumen AI Loop] (no subject)}"
BODY="$(cat)"

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
LOG_DIR="$ROOT/docs/project/redesign/loop-runs"
mkdir -p "$LOG_DIR"
LOG="$LOG_DIR/notifications.log"

# 1. Local independent record (never fails the notification).
{
  printf '===== %s =====\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  printf 'To: %s\n' "$TO"
  printf 'Subject: %s\n\n' "$SUBJECT"
  printf '%s\n\n' "$BODY"
} >> "$LOG"

# 2. Real email via msmtp (best-effort; a failure here does not fail the loop —
#    the local log above already captured the alert).
if command -v msmtp >/dev/null 2>&1; then
  if {
    printf 'To: %s\n' "$TO"
    printf 'From: %s\n' "numanibnmazid@gmail.com"
    printf 'Subject: %s\n' "$SUBJECT"
    printf 'Content-Type: text/plain; charset=UTF-8\n\n'
    printf '%s\n' "$BODY"
  } | msmtp "$TO" 2>>"$LOG_DIR/msmtp-errors.log"; then
    echo "notify-email: logged + sent real email to $TO via msmtp"
  else
    echo "notify-email: logged to $LOG; msmtp send failed (see loop-runs/msmtp-errors.log — likely Keychain app password not set yet)"
  fi
else
  echo "notify-email: appended to $LOG (msmtp not installed — local log only)"
fi
