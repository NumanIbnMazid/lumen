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
# DEFAULT BEHAVIOR: append the alert to a local, gitignored log — a guaranteed
# independent sink. Replace the `tee`/append line with a real mail command
# (msmtp, himalaya, sendmail, a curl to Resend/Postmark, etc.) to get real email:
#
#   printf '%s\n\n%s\n' "$SUBJECT" "$BODY" | msmtp "$TO"
#
# so this file is the ONE place to wire your provider later.
set -euo pipefail

TO="${1:-numanibnmazid@gmail.com}"
SUBJECT="${2:-[Lumen AI Loop] (no subject)}"
BODY="$(cat)"

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
LOG_DIR="$ROOT/docs/project/redesign/loop-runs"
mkdir -p "$LOG_DIR"
LOG="$LOG_DIR/notifications.log"

{
  printf '===== %s =====\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  printf 'To: %s\n' "$TO"
  printf 'Subject: %s\n\n' "$SUBJECT"
  printf '%s\n\n' "$BODY"
} >> "$LOG"

echo "notify-email fallback: appended to $LOG (recipient $TO)"
