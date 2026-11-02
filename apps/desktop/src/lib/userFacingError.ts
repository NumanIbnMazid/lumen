export type UserFacingError = {
  title: string;
  userMessage: string;
  /** Stable category for support / bug reports (no vendor or library names). */
  code: string;
  /** Text for the Copy button: safe to paste when reporting an issue. */
  copyReportText: string;
};

const C_DATA_CONSTRAINT = 'DATA_CONSTRAINT';
const C_DATABASE = 'DATABASE_ERROR';
const C_FILE = 'FILE_ACCESS';
const C_NETWORK = 'NETWORK';
const C_UNKNOWN = 'UNEXPECTED';
const C_SIGNIN_CLOUD = 'SIGNIN_CLOUD';
const C_SIGNIN_CREDENTIALS = 'SIGNIN_CREDENTIALS';
const C_DEVICE_SETTINGS = 'DEVICE_SETTINGS';
const C_PLAN = 'PLAN_LIMIT';
/** Managed cloud is configured but no session is active — distinct from
 *  `C_SIGNIN_CLOUD`, which is the OAuth/loopback flow itself failing. */
const C_SIGNIN_REQUIRED = 'SIGNIN_REQUIRED';

/**
 * The Managed transcription & AI panel's own explanation (Settings →
 * Transcription, `ManagedConfigPanel.tsx`) for why there is no live caption
 * backend when Storage & backup is configured but the reader has not signed in —
 * the same precondition that panel reports as `Live caption backend: None
 * (idle)`. Exported as one constant, imported by that panel and by every
 * other surface that needs to say the same thing (LUM-0236), so the wording
 * cannot drift between "one tab away" and the Record path.
 */
export const MANAGED_SIGNIN_REQUIRED_MESSAGE =
  'Sign in under Storage & backup to use live captions, recaps, and the AI Assistant with your Lumen plan. No API keys are required — your subscription covers vendor access.';

/**
 * Message-only fallback for {@link shouldOfferCloudSyncRoute} — prefer that
 * function. An exact comparison against the shared constant, never a loose
 * substring check: see {@link shouldOfferCloudSyncRoute}'s doc comment for
 * why this file has two different rules for recognising the same sentence,
 * and which one governs which caller.
 */
export function isManagedSignInRequiredMessage(message: string | null | undefined): boolean {
  return message === MANAGED_SIGNIN_REQUIRED_MESSAGE;
}

/**
 * True when a live-captions refusal should offer the Settings → Storage & backup
 * route. `HomeLiveCaptions`, `PulsePlanNotice`, and `LiveCaptionsQuotaBanner`
 * all render whatever `liveCaptionsWarning` the backend sent, but only this
 * one precondition has a concrete, one-click remedy — a plan-limit or
 * vendor-unreachable message needs a different remedy (or none).
 *
 * Keys on the typed `reason` first: `useRecording.ts` carries
 * `liveCaptionsBlockedReason` alongside the message, sourced from the
 * `live-captions-blocked` event's `reason` field, which is `'not_signed_in'`
 * exactly when Rust's `is_not_signed_in_kickoff_failure` matched (LUM-0236).
 * Falls back to {@link isManagedSignInRequiredMessage}'s message comparison
 * only when no reason reached the frontend — today that is exactly one path,
 * `setLiveCaptionsKickoffState`'s generic `failed` branch, a same-tick
 * transient immediately overwritten by the typed `live-captions-blocked`
 * event (see LUM-0236 review finding 4). Never a substring match: that would
 * risk offering this remedy for an unrelated failure that happens to mention
 * signing in.
 *
 * **Why this file has two different rules for the same sentence.** This exact
 * comparison governs `liveCaptionsWarning`, which `useRecording.ts` always
 * normalises to the literal {@link MANAGED_SIGNIN_REQUIRED_MESSAGE} constant
 * before it reaches a surface (never a wrapped or prefixed variant) — so an
 * exact match is both safe and strictly preferable there.
 * {@link describeUnknownError}'s substring rule (`'sign in under'` +
 * `'cloud & sync'`, further down in this file) governs a different input
 * entirely: an arbitrary thrown value of unknown shape reaching a `catch`
 * block, which callers are free to wrap or prefix (e.g.
 * `` `config request failed: ${msg}` ``) — it has to tolerate that shape to
 * still classify the failure instead of falling through to `UNEXPECTED`.
 * Neither rule is wrong for its own caller; do not swap them.
 */
export function shouldOfferCloudSyncRoute(
  reason: string | null | undefined,
  message: string | null | undefined
): boolean {
  if (reason != null) return reason === 'not_signed_in';
  return isManagedSignInRequiredMessage(message);
}

function compact(s: string): string {
  return s.replace(/\s+/g, ' ').trim();
}

/** Parse `quota_blocked: {"error":"blocked","reason":"…"}` from backend strings. */
export function parseQuotaBlockedReason(raw: string): string | null {
  const lower = raw.toLowerCase();
  if (!lower.includes('quota_blocked')) return null;
  const jsonStart = raw.indexOf('{');
  if (jsonStart < 0) return null;
  try {
    const body = JSON.parse(raw.slice(jsonStart)) as { reason?: string };
    return body.reason ?? null;
  } catch {
    return null;
  }
}

export function isQuotaBlockedError(reason: unknown): boolean {
  return (
    parseQuotaBlockedReason(stringifyReason(reason)) !== null ||
    stringifyReason(reason).toLowerCase().includes('quota_blocked')
  );
}

export function userMessageForQuotaReason(reason: string | null): string {
  switch (reason) {
    case 'subscription_inactive':
      return 'Live captions need an active Lumen plan. Claim a free trial or subscribe at lumen.app, then open Settings → Storage & backup and tap Refresh plan.';
    case 'minutes_exhausted':
      return 'You have used all transcription minutes on your plan. Upgrade or wait for your billing period to renew.';
    case 'credits_exhausted':
      return 'You have used all AI credits on your plan. Upgrade or wait for your billing period to renew.';
    case 'concurrency_limit':
      return 'Another live transcription session is already running on your account. Stop it first, then try again.';
    case 'snapshot_expired':
      return 'Your plan snapshot expired. Open Settings → Storage & backup and tap Refresh plan, then try again.';
    case 'feature_not_in_plan':
      return 'High-accuracy batch re-transcription is not included on your current plan. Upgrade at lumen.app, then refresh under Settings → Storage & backup.';
    default:
      return 'Cloud transcription is unavailable on your current plan. Check Settings → Storage & backup.';
  }
}

export function describeQuotaBlockedError(reason: unknown): UserFacingError | null {
  const raw = redactPaths(compact(stringifyReason(reason)));
  const blockedReason = parseQuotaBlockedReason(raw);
  if (!blockedReason && !raw.toLowerCase().includes('quota_blocked')) return null;
  const userMessage = userMessageForQuotaReason(blockedReason);
  return {
    title: 'Cloud transcription unavailable',
    userMessage,
    code: C_PLAN,
    copyReportText: buildCopyBlock(
      C_PLAN,
      blockedReason
        ? `Quota blocked while starting live transcription (${blockedReason}).`
        : 'Quota blocked while starting live transcription.'
    ),
  };
}

/**
 * Strip absolute home-directory paths (which embed the OS username → PII) from a
 * string before it lands anywhere shareable — a diagnostic bundle, a log line, a
 * copy-report. Exported so raw error text captured outside the `describeUnknownError`
 * path (e.g. the synchronous `window.onerror` handler) can be redacted the same way.
 */
export function redactPaths(s: string): string {
  return s
    .replace(/\/Users\/[^)\s'"]+/g, '[folder]')
    .replace(/\/home\/[^)\s'"]+/g, '[folder]')
    .replace(/C:\\Users\\[^)\s'"]+/gi, '[folder]');
}

// Distinctive secret/PII shapes (low false-positive) to strip from raw error text
// that lands in the shareable diagnostic buffer / logs. JWT before Bearer so a
// `Bearer eyJ…` collapses cleanly; email last.
const JWT_RE = /\beyJ[a-z0-9_-]+\.[a-z0-9_-]+\.[a-z0-9_-]+/gi;
const BEARER_RE = /\bbearer\s+[a-z0-9._-]+/gi;
const EMAIL_RE = /[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}/gi;

/**
 * {@link redactPaths} plus emails and Bearer/JWT tokens. Use for raw error text
 * headed to the client-error buffer or log file — both feed the "Copy diagnostic
 * report" bundle users paste into public issues, which must never carry a token,
 * email, or username-path (LUM-0060). Patterns are deliberately distinctive to
 * avoid mangling ordinary error prose.
 */
export function redactSensitive(s: string): string {
  return redactPaths(s)
    .replace(JWT_RE, '[token]')
    .replace(BEARER_RE, 'bearer [token]')
    .replace(EMAIL_RE, '[email]');
}

function stringifyReason(reason: unknown): string {
  if (reason == null) return 'Unknown error';
  if (typeof reason === 'string') return reason;
  if (reason instanceof Error) {
    return compact(`${reason.name}: ${reason.message}`);
  }
  try {
    return JSON.stringify(reason);
  } catch {
    return String(reason);
  }
}

/** True when a newer Google OAuth attempt replaced this one — not a user-facing error. */
export function isOAuthFlowSupersededError(reason: unknown): boolean {
  return stringifyReason(reason).toLowerCase().includes('oauth_flow_superseded');
}

/** User-safe copy for cloud OAuth / loopback failures (no ports, URLs, or vendor strings). */
function userMessageForCloudSignInFailure(lower: string): string {
  if (
    lower.includes('still waiting for the browser') ||
    lower.includes('another sign-in is already in progress') ||
    lower.includes('sign-in attempt is still')
  ) {
    return 'A sign-in is still finishing in the background. If you closed the browser tab, wait about a minute, then try Continue with Google again.';
  }
  if (lower.includes('could not open your browser')) {
    return 'Cloud sign-in could not open your browser. Check that a default browser is set, then try again.';
  }
  if (
    lower.includes('did not finish in the browser') ||
    lower.includes('cloud sign-in did not finish') ||
    lower.includes('did not complete in the browser')
  ) {
    return 'Cloud sign-in did not finish in the browser. Try again.';
  }
  if (lower.includes('cloud sign-in could not be verified')) {
    return 'Cloud sign-in could not be verified. Try again.';
  }
  if (lower.includes('sign-in timed out')) {
    return 'Sign-in timed out. Close extra browser tabs and try again.';
  }
  return 'Cloud sign-in could not start. Try again in a few seconds. For technical details, open Help → Diagnostics and copy the diagnostic report.';
}

/**
 * Maps thrown values (including backend strings) to user-safe copy and a support bundle without
 * exposing implementation details.
 */
export function describeUnknownError(reason: unknown): UserFacingError {
  const quota = describeQuotaBlockedError(reason);
  if (quota) return quota;

  const raw = redactPaths(compact(stringifyReason(reason)));
  const lower = raw.toLowerCase();

  // LUM-0236: managed cloud is configured but no session is active. Rust's
  // `require_managed_cloud_session` (and the reused Settings → Transcription
  // sentence) both read "sign in under … cloud & sync … lumen plan" — matching
  // that combination, rather than a single generic word like "sign", keeps this
  // from swallowing an unrelated failure that happens to mention signing in.
  // The live-captions kick-off itself never reaches this function — it is
  // refused gracefully and typed as `not_signed_in` for `liveCaptionsWarning`
  // (`useRecording.ts`) instead of throwing. This is the backstop for any other
  // cloud-gated command on the record-start path that *does* throw the raw
  // sentence, so it is classified instead of falling through to `UNEXPECTED`.
  // A substring match is deliberate *here* — an arbitrary thrown value may be
  // wrapped or prefixed. `shouldOfferCloudSyncRoute`'s doc comment (above)
  // explains why the store-value path instead needs an exact match, and is
  // the rule that governs `liveCaptionsWarning`, not this one.
  if (
    lower.includes('sign in under') &&
    (lower.includes('storage & backup') || lower.includes('cloud & sync'))
  ) {
    return {
      title: 'Sign in required',
      userMessage: MANAGED_SIGNIN_REQUIRED_MESSAGE,
      code: C_SIGNIN_REQUIRED,
      copyReportText: buildCopyBlock(
        C_SIGNIN_REQUIRED,
        'Action needs a signed-in Lumen account — managed cloud is configured but no session is active.'
      ),
    };
  }

  if (lower.includes('speechmatics_unconfigured') || lower.includes('lumen_speechmatics_api_key')) {
    return {
      title: 'Cloud transcription unavailable',
      userMessage:
        'Cloud transcription is not configured on the Lumen API server yet. If you self-host apps/api, set LUMEN_SPEECHMATICS_API_KEY from the Speechmatics portal and restart the API.',
      code: C_NETWORK,
      copyReportText: buildCopyBlock(
        C_NETWORK,
        'Speechmatics vendor key missing on apps/api (speechmatics_unconfigured).'
      ),
    };
  }

  if (lower.includes('fake-batch-token')) {
    return {
      title: 'Cloud transcription unavailable',
      userMessage:
        'Cloud transcription is not configured on the Lumen API server yet. Set LUMEN_SPEECHMATICS_API_KEY on apps/api and restart it.',
      code: C_NETWORK,
      copyReportText: buildCopyBlock(
        C_NETWORK,
        'Desktop received a fake batch token from apps/api.'
      ),
    };
  }

  if (lower.includes('assemblyai_unconfigured') || lower.includes('lumen_assemblyai_api_key')) {
    return {
      title: 'Cloud AI unavailable',
      userMessage:
        'Cloud recap and chat are not configured on the Lumen API server yet. If you self-host apps/api, set LUMEN_ASSEMBLYAI_API_KEY and restart the API.',
      code: C_NETWORK,
      copyReportText: buildCopyBlock(
        C_NETWORK,
        'AssemblyAI vendor key missing on apps/api (assemblyai_unconfigured).'
      ),
    };
  }

  if (
    lower.includes('llm_upstream_failed') ||
    lower.includes('recap http 502') ||
    lower.includes('recap http 504') ||
    lower.includes('chat http 502') ||
    lower.includes('chat http 504')
  ) {
    return {
      title: 'Cloud AI did not finish',
      userMessage:
        'Cloud AI could not return a usable result. Your recording and existing recap are safe; try again.',
      code: C_NETWORK,
      copyReportText: buildCopyBlock(
        C_NETWORK,
        'Cloud AI failed upstream. The recording and existing recap were preserved.'
      ),
    };
  }

  if (
    lower.includes('invalid login') ||
    lower.includes('invalid email or password') ||
    lower.includes('invalid credentials')
  ) {
    return {
      title: 'Could not sign in',
      userMessage: 'Email or password is incorrect. Try again or use the password reset option.',
      code: C_SIGNIN_CREDENTIALS,
      copyReportText: buildCopyBlock(
        C_SIGNIN_CREDENTIALS,
        'Email/password sign-in was rejected (invalid credentials).'
      ),
    };
  }

  if (
    lower.includes('cloud sign-in could not start') ||
    lower.includes('another sign-in is already in progress') ||
    lower.includes('sign-in attempt is still') ||
    lower.includes('still waiting for the browser') ||
    lower.includes('cloud sign-in could not open your browser') ||
    lower.includes('cloud sign-in did not finish') ||
    lower.includes('cloud sign-in could not be verified') ||
    lower.includes('did not complete in the browser') ||
    lower.includes('sign-in timed out') ||
    lower.includes('address already in use') ||
    lower.includes('57483') ||
    lower.includes('could not listen for oauth') ||
    lower.includes('oauth/callback') ||
    lower.includes('allow redirect')
  ) {
    return {
      title: 'Cloud sign-in did not complete',
      userMessage: userMessageForCloudSignInFailure(lower),
      code: C_SIGNIN_CLOUD,
      copyReportText: buildCopyBlock(
        C_SIGNIN_CLOUD,
        'Cloud sign-in failed locally (browser or loopback). Use Help → Diagnostics → Copy diagnostic report for technical detail.'
      ),
    };
  }

  if (lower.includes('cannot be removed from the device list')) {
    return {
      title: 'Cannot remove this device',
      userMessage:
        'This computer is running Lumen and stays on the device list while you use the app here.',
      code: C_DEVICE_SETTINGS,
      copyReportText: buildCopyBlock(
        C_DEVICE_SETTINGS,
        'User tried to soft-remove the install device row from Settings.'
      ),
    };
  }

  if (lower.includes('not on your list anymore')) {
    return {
      title: 'Device not found',
      userMessage:
        'That device is no longer on your list. Close and reopen Settings if it still appears.',
      code: C_DEVICE_SETTINGS,
      copyReportText: buildCopyBlock(
        C_DEVICE_SETTINGS,
        'remove_device returned not found (stale list or user_id mismatch).'
      ),
    };
  }

  // SQLite: only FK misuse gets the “dependency” copy; other constraints are broader DB issues.
  if (lower.includes('foreign key constraint')) {
    return {
      title: 'Could not complete the action',
      userMessage:
        'Something in your library still depends on data we tried to remove. Try again in a moment. If this keeps happening, restart the app and retry.',
      code: C_DATA_CONSTRAINT,
      copyReportText: buildCopyBlock(
        C_DATA_CONSTRAINT,
        'Data dependency prevented completing the action. Try again after restarting the app.'
      ),
    };
  }

  if (
    lower.includes('not null constraint') ||
    lower.includes('unique constraint') ||
    lower.includes('check constraint') ||
    lower.includes('constraint failed')
  ) {
    return {
      title: 'Could not save changes',
      userMessage:
        'There was a problem updating your local library. Try again. If it continues, restart the app.',
      code: C_DATABASE,
      copyReportText: buildCopyBlock(
        C_DATABASE,
        'A database constraint prevented completing the action.'
      ),
    };
  }

  if (
    lower.includes('permission denied') ||
    lower.includes('access denied') ||
    lower.includes('eacces')
  ) {
    return {
      title: 'File access problem',
      userMessage:
        'The app could not read or write a file it needs. Check that your disk is available and that other apps are not locking the same folder.',
      code: C_FILE,
      copyReportText: buildCopyBlock(C_FILE, 'File access was denied when completing the action.'),
    };
  }

  if (
    lower.includes('network') ||
    lower.includes('fetch') ||
    lower.includes('connection refused') ||
    lower.includes('timed out') ||
    lower.includes('timeout')
  ) {
    return {
      title: 'Connection problem',
      userMessage: 'A network request failed. Check your connection and try again.',
      code: C_NETWORK,
      copyReportText: buildCopyBlock(C_NETWORK, 'A network request failed.'),
    };
  }

  if (
    lower.includes('database') ||
    lower.includes('sqlite') ||
    lower.includes('rusqlite') ||
    lower.includes('disk i/o')
  ) {
    return {
      title: 'Could not save changes',
      userMessage:
        'There was a problem reading or updating your local library. Try again. If it continues, restart the app.',
      code: C_DATABASE,
      copyReportText: buildCopyBlock(C_DATABASE, 'Local library update failed.'),
    };
  }

  return {
    title: 'Something went wrong',
    userMessage:
      'An unexpected problem occurred. Try again. If it keeps happening, use Copy details below when reporting the issue.',
    code: C_UNKNOWN,
    copyReportText: buildCopyBlock(C_UNKNOWN, 'Unexpected error while completing the action.'),
  };
}

function buildCopyBlock(code: string, summaryLine: string): string {
  const ref =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `${Date.now()}`;
  const time = new Date().toISOString();
  return [
    'Lumen — issue report (safe to share)',
    `Time: ${time}`,
    `Reference: ${ref}`,
    `Code: ${code}`,
    '',
    summaryLine,
  ].join('\n');
}
