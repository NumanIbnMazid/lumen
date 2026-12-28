import { classifyChatgptPlanError } from './chatgptPlanError.js';
import {
  type ErrorContext,
  errorEvidence,
  safeAction,
  safeTechnicalSignature,
} from './safeErrorMetadata.js';
export type { ErrorContext } from './safeErrorMetadata.js';

type Classification = {
  title: string;
  userMessage: string;
  code: string;
  summary: string;
};

export type UserFacingError = {
  title: string;
  userMessage: string;
  /** Stable category for support / bug reports (no vendor or library names). */
  code: string;
  /** Text for the Copy button: safe to paste when reporting an issue. */
  copyReportText: string;
  reference: string;
  time: string;
  action: string;
  command?: string;
  diagnostic: string;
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

const QUOTA_REASONS = new Set([
  'subscription_inactive',
  'minutes_exhausted',
  'credits_exhausted',
  'concurrency_limit',
  'snapshot_expired',
  'feature_not_in_plan',
]);

/** Parse `quota_blocked: {"error":"blocked","reason":"…"}` from backend strings. */
export function parseQuotaBlockedReason(input: string): string | null {
  const raw = input.slice(0, 8192);
  const lower = raw.toLowerCase();
  if (!lower.includes('quota_blocked')) return null;
  const jsonStart = raw.indexOf('{');
  if (jsonStart < 0) return null;
  try {
    let end = jsonStart;
    let depth = 0;
    let inString = false;
    let escaped = false;
    for (; end < raw.length; end++) {
      const char = raw[end];
      if (inString) {
        if (escaped) escaped = false;
        else if (char === '\\') escaped = true;
        else if (char === '"') inString = false;
      } else if (char === '"') inString = true;
      else if (char === '{') depth++;
      else if (char === '}' && --depth === 0) {
        end++;
        break;
      }
    }
    const body = JSON.parse(raw.slice(jsonStart, end)) as { reason?: string };
    return typeof body?.reason === 'string' && QUOTA_REASONS.has(body.reason) ? body.reason : null;
  } catch {
    return null;
  }
}

export function isQuotaBlockedError(reason: unknown): boolean {
  return errorEvidence(reason).toLowerCase().includes('quota_blocked');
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

function classifyQuotaBlockedError(raw: string): Classification | null {
  const blockedReason = parseQuotaBlockedReason(raw);
  if (!blockedReason && !raw.toLowerCase().includes('quota_blocked')) return null;
  const userMessage = userMessageForQuotaReason(blockedReason);
  return {
    title: 'Cloud transcription unavailable',
    userMessage,
    code: C_PLAN,
    summary: blockedReason
      ? `Quota blocked while starting live transcription (${blockedReason}).`
      : 'Quota blocked while starting live transcription.',
  };
}

/** Remove recognizable home paths. This is not a safe-report boundary for arbitrary text. */
export function redactPaths(s: string): string {
  return s
    .replace(/\/Users\/[^)\s'"]+/g, '[folder]')
    .replace(/\/home\/[^)\s'"]+/g, '[folder]')
    .replace(/C:\\Users\\[^)\s'"]+/gi, '[folder]');
}

const JWT_RE = /\beyJ[a-z0-9_-]+\.[a-z0-9_-]+\.[a-z0-9_-]+/gi;
const BEARER_RE = /\bbearer\s+[a-z0-9._-]+/gi;
const EMAIL_RE = /[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}/gi;

/** Legacy display redaction only. Use describeUnknownError for shareable diagnostics. */
export function redactSensitive(s: string): string {
  return redactPaths(s)
    .replace(JWT_RE, '[token]')
    .replace(BEARER_RE, 'bearer [token]')
    .replace(EMAIL_RE, '[email]');
}

/** True when a newer Google OAuth attempt replaced this one — not a user-facing error. */
export function isOAuthFlowSupersededError(reason: unknown): boolean {
  return errorEvidence(reason).toLowerCase().includes('oauth_flow_superseded');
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
function classifyPersonalAIError(lower: string): Classification | null {
  const planError = classifyChatgptPlanError(lower);
  if (planError) return planError;
  const provider = (['AssemblyAI', 'OpenAI', 'Anthropic'] as const).find((name) =>
    lower.includes(`add your ${name.toLowerCase()} api key`)
  );
  if (provider) {
    return {
      title: 'Personal AI key needed',
      code: 'AI_CONFIGURATION',
      userMessage: `Add your ${provider} API key in Settings → AI & summaries → Personal AI, then retry. API access uses the provider’s API billing.`,
      summary: 'The selected personal AI provider has no configured API key.',
    };
  }
  if (lower.includes('api key contains invalid characters')) {
    return {
      title: 'API key needs attention',
      code: 'AI_CONFIGURATION',
      userMessage:
        'Re-enter the API key in Settings → AI & summaries → Personal AI. Copy only the key itself, without surrounding text or line breaks, then retry.',
      summary: 'The configured API key contained invalid characters.',
    };
  }
  if (lower.includes('enable sending meeting text to claude code')) {
    return {
      title: 'Claude Code sharing needs consent',
      code: 'AI_CONSENT_REQUIRED',
      userMessage:
        'Review and enable sending meeting text to Claude Code in Settings → AI & summaries → Personal AI before using this connection.',
      summary: 'The user has not enabled meeting-text sharing with Claude Code.',
    };
  }
  if (lower.includes('could not verify claude code sign-in')) {
    return {
      title: 'Could not check Claude Code sign-in',
      code: 'AI_CLI_STATUS',
      userMessage:
        'Run claude auth status in Terminal using the executable selected in Settings → AI & summaries → Personal AI. If the check fails, update the official Claude Code CLI and retry. Lumen has not confirmed whether you are signed in.',
      summary: 'The Claude Code sign-in status check could not be completed or read.',
    };
  }
  if (lower.includes('claude code is not signed in')) {
    return {
      title: 'Sign in to Claude Code',
      code: 'AI_CLI_SIGN_IN',
      userMessage:
        'Run claude auth login in Terminal using the executable selected in Settings → AI & summaries → Personal AI, complete sign-in, then retry in Lumen. Signing in to Claude Desktop does not sign in the Claude Code CLI.',
      summary: 'The selected Claude Code CLI reported that it is not signed in.',
    };
  }
  if (
    lower.includes('claude code was not found') ||
    lower.includes('set the claude code executable') ||
    lower.includes('could not start claude code')
  ) {
    return {
      title: 'Claude Code setup needed',
      code: 'AI_CLI_SETUP',
      userMessage:
        'Install the official Claude Code CLI, sign in through its own interface, and check its executable path and file permissions in Settings → AI & summaries → Personal AI.',
      summary: 'The selected Claude Code executable was missing or could not start.',
    };
  }
  if (lower.includes('claude code timed out')) {
    return {
      title: 'Claude Code took too long',
      code: 'AI_TIMEOUT',
      userMessage:
        'Try a shorter request. Check Claude Code in its own interface, or choose another configured provider in Settings → AI & summaries.',
      summary: 'The Claude Code request exceeded its time limit.',
    };
  }
  if (
    lower.includes('claude code did not accept the request') ||
    lower.includes('claude code could not complete the request') ||
    lower.includes('claude code did not return a completed text result')
  ) {
    return {
      title: 'Claude Code could not complete the request',
      code: 'AI_CLI_REQUEST',
      userMessage:
        'Open the official Claude Code CLI and check its sign-in, usage limits and installation. Once it can accept a request there, retry in Lumen.',
      summary:
        'Claude Code did not produce a completed response; the exact cause was not reported.',
    };
  }
  if (
    /enter a valid (?:assemblyai|openai|anthropic|claude code) model id/.test(lower) ||
    lower.includes('does not have verified support for that reasoning effort')
  ) {
    return {
      title: 'Model or effort needs attention',
      code: 'AI_MODEL_CONFIGURATION',
      userMessage:
        'Check the model ID in Settings → AI & summaries → Personal AI. Choose Provider default effort or a supported model and effort combination; availability depends on your selected connection.',
      summary: 'The selected model ID or reasoning effort did not pass configuration validation.',
    };
  }
  if (lower.includes('choose a supported personal ai provider')) {
    return {
      title: 'Choose a Personal AI provider',
      code: 'AI_CONFIGURATION',
      userMessage:
        'Select a supported provider in Settings → AI & summaries → Personal AI, configure its connection, then retry.',
      summary: 'The personal AI provider selection was unsupported.',
    };
  }
  if (
    lower.includes('the ai request is too large') ||
    lower.includes('the ai response exceeded the size limit')
  ) {
    return {
      title: 'AI request or response is too large',
      code: 'AI_REQUEST_LIMIT',
      userMessage: 'Use a shorter conversation or a smaller transcript selection, then retry.',
      summary: 'The AI request or response exceeded the supported size limit.',
    };
  }
  return null;
}

function classifyUnknownError(raw: string, command?: string): Classification {
  const quota = classifyQuotaBlockedError(raw);
  if (quota) return quota;

  const lower = raw.toLowerCase();
  const personalAI = classifyPersonalAIError(lower);
  if (personalAI) return personalAI;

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
      summary:
        'Action needs a signed-in Lumen account — managed cloud is configured but no session is active.',
    };
  }

  if (lower.includes('speechmatics_unconfigured') || lower.includes('lumen_speechmatics_api_key')) {
    return {
      title: 'Cloud transcription unavailable',
      userMessage:
        'Cloud transcription is not configured on the Lumen API server yet. If you self-host apps/api, set LUMEN_SPEECHMATICS_API_KEY from the Speechmatics portal and restart the API.',
      code: C_NETWORK,
      summary: 'Speechmatics vendor key missing on apps/api (speechmatics_unconfigured).',
    };
  }

  if (lower.includes('fake-batch-token')) {
    return {
      title: 'Cloud transcription unavailable',
      userMessage:
        'Cloud transcription is not configured on the Lumen API server yet. Set LUMEN_SPEECHMATICS_API_KEY on apps/api and restart it.',
      code: C_NETWORK,
      summary: 'Desktop received a fake batch token from apps/api.',
    };
  }

  if (lower.includes('assemblyai_unconfigured') || lower.includes('lumen_assemblyai_api_key')) {
    return {
      title: 'Cloud AI unavailable',
      userMessage:
        'Cloud recap and chat are not configured on the Lumen API server yet. If you self-host apps/api, set LUMEN_ASSEMBLYAI_API_KEY and restart the API.',
      code: C_NETWORK,
      summary: 'AssemblyAI vendor key missing on apps/api (assemblyai_unconfigured).',
    };
  }

  if (
    lower.includes('browser preview cannot') ||
    lower.includes('only available in the desktop app')
  ) {
    return {
      title: 'Desktop app required',
      code: 'DESKTOP_REQUIRED',
      userMessage:
        'This action needs the desktop app. Open Lumen on your computer and try there; the browser preview cannot access native recording or backup files.',
      summary: 'The current browser surface does not support this desktop action.',
    };
  }
  if (/unknown (?:ipc )?command|command.{0,80}not found/i.test(raw)) {
    return {
      title: 'Action unavailable in this version',
      code: 'COMMAND_UNAVAILABLE',
      userMessage:
        'This version of Lumen does not provide the requested action. Close and reopen the app. If it continues, install a matching, current desktop build.',
      summary: 'The desktop command was unavailable.',
    };
  }
  if (command === 'cleanup_personal_backups') {
    return {
      title: 'Check the backup folder before retrying cleanup',
      code: 'BACKUP_CLEANUP',
      userMessage:
        'Open the selected backup folder and inspect any Cleanup pending folders for retained copies. Some selected copies may already have been removed. Reconnect the drive if needed, then review older copies again before another cleanup.',
      summary: 'Backup cleanup could not confirm that all selected copies were removed.',
    };
  }
  if (
    /backup changed (?:after preview|during restore)|backup file changed while|backup integrity check failed|backup (?:manifest|file) is incomplete/i.test(
      raw
    )
  ) {
    return {
      title: 'Backup needs a fresh preview',
      code: 'BACKUP_INTEGRITY',
      userMessage:
        'The backup changed or failed its integrity check. Let the complete backup finish syncing, then preview it again before restoring.',
      summary: 'A backup safety check refused the restore.',
    };
  }
  if (
    /selected folder is unavailable|folder (?:is )?disconnected|required backup file is missing|could not open (?:the selected folder|a backup file)|could not (?:read|write) a backup file/i.test(
      raw
    )
  ) {
    return {
      title: 'Backup location unavailable',
      code: C_FILE,
      userMessage:
        'Lumen could not access the selected folder or backup file. Reconnect the drive, make the files available locally, or select an existing folder, then retry.',
      summary: 'The selected backup location or required file was unavailable.',
    };
  }

  if (/\bINVALID_AI_RESPONSE\b/.test(raw)) {
    return {
      title: 'AI response could not be read',
      code: 'INVALID_AI_RESPONSE',
      userMessage:
        'The AI response did not match the expected format. Retry the request. If it continues, check the selected provider and model in Settings or copy the issue details.',
      summary: 'The AI response failed the expected response format check.',
    };
  }

  const captionVendor = (
    [
      ['soniox', 'Soniox'],
      ['speechmatics', 'Speechmatics'],
      ['elevenlabs', 'ElevenLabs'],
    ] as const
  ).find(([key]) => lower.includes(key))?.[1];
  if (
    lower.includes('live_captions_not_configured') ||
    (captionVendor &&
      /(?:no|missing|not configured|not set|configure|add).{0,100}api[ _-]?key|api[ _-]?key.{0,100}(?:missing|not configured|not set|required)/i.test(
        raw
      ))
  ) {
    return {
      title: 'Live captions need setup',
      userMessage: `Add ${captionVendor ? `a ${captionVendor}` : 'a transcription provider'} API key in Settings → Transcription before your next recording. Audio recording works without live captions.`,
      code: 'CAPTIONS_NOT_CONFIGURED',
      summary:
        'Live captions could not start because a transcription provider key is not configured.',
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
      summary: 'Cloud AI failed upstream. The recording and existing recap were preserved.',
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
      summary: 'Email/password sign-in was rejected (invalid credentials).',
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
      summary:
        'Cloud sign-in failed locally (browser or loopback). Use Help → Diagnostics → Copy diagnostic report for technical detail.',
    };
  }

  if (lower.includes('cannot be removed from the device list')) {
    return {
      title: 'Cannot remove this device',
      userMessage:
        'This computer is running Lumen and stays on the device list while you use the app here.',
      code: C_DEVICE_SETTINGS,
      summary: 'User tried to soft-remove the install device row from Settings.',
    };
  }

  if (lower.includes('not on your list anymore')) {
    return {
      title: 'Device not found',
      userMessage:
        'That device is no longer on your list. Close and reopen Settings if it still appears.',
      code: C_DEVICE_SETTINGS,
      summary: 'remove_device returned not found (stale list or user_id mismatch).',
    };
  }

  if (
    /(?:microphone|screen|system audio|audio capture).{0,100}(?:permission|denied|not authorized)|(?:permission|not allowed).{0,100}(?:microphone|screen|system audio)/i.test(
      raw
    ) ||
    (lower.includes('notallowederror') &&
      (command === 'start_recording' || command === 'start_transcription'))
  ) {
    return {
      title: 'Recording permission needed',
      userMessage:
        'Lumen could not access an audio source. Check microphone and screen/system-audio recording permissions in system settings, then try again. Restart Lumen if the system asks you to.',
      code: 'CAPTURE_PERMISSION',
      summary: 'The system denied access to an audio capture source.',
    };
  }
  if (lower.includes('notallowederror') || lower.includes('securityerror')) {
    return {
      title: 'System permission needed',
      code: 'PERMISSION_REQUIRED',
      userMessage:
        'The system blocked this action. Check the app’s permissions for this operation in system or browser settings, then retry.',
      summary: 'The system refused permission for the action.',
    };
  }
  if (
    /no transcript lines were produced for \d+(?:\.\d+)?s of audio \(\d+(?:\.\d+)?s could not be delivered/i.test(
      raw
    )
  ) {
    return {
      title: 'Live captions connection fell behind',
      userMessage:
        'Audio could not be delivered to the live caption service in time. Your local recording is saved; check your network connection and retry.',
      code: C_NETWORK,
      summary: 'Live caption audio uplink dropped frames and committed no transcript lines.',
    };
  }
  if (
    /no transcript lines were produced for \d+(?:\.\d+)?s of audio \(completion state:\s*complete\)/i.test(
      raw
    )
  ) {
    return {
      title: 'No speech detected',
      userMessage:
        'Live captions received the audio stream, but no speech was detected. Check that your microphone is unmuted, the right input device is selected, and microphone permission is allowed in system settings.',
      code: 'NO_SPEECH_DETECTED',
      summary: 'The live caption stream completed cleanly without detecting speech.',
    };
  }
  if (
    /no transcript lines were produced for \d+(?:\.\d+)?s of audio \(completion state:/i.test(raw)
  ) {
    return {
      title: 'Live captions interrupted',
      userMessage:
        'The live caption stream ended before confirming completion, and no lines were committed. Your local recording is saved; check your connection and retry.',
      code: C_NETWORK,
      summary: 'The live caption stream ended in an incomplete state without committing lines.',
    };
  }
  if (
    /(?:no|missing|unavailable|not found|disconnected).{0,50}(?:input device|audio device|microphone)|(?:input device|audio device|microphone).{0,50}(?:unavailable|not found|disconnected)|failed.{0,50}(?:input stream|audio input|microphone)/i.test(
      raw
    ) ||
    (lower.includes('notreadableerror') && command === 'start_recording')
  ) {
    return {
      title: 'Audio device unavailable',
      userMessage:
        'Lumen could not open the audio input. Connect or select an available microphone in Settings → Audio, close apps that may be using it exclusively, then try again.',
      code: 'AUDIO_DEVICE',
      summary: 'The audio input could not be opened.',
    };
  }
  if (/\benospc\b|no space left|disk (?:is )?full/i.test(raw)) {
    return {
      title: 'Not enough disk space',
      code: 'STORAGE_FULL',
      userMessage:
        'The disk is full. Free space on the recording or export drive, then retry. Avoid deleting recordings you have not backed up.',
      summary: 'The storage device reported insufficient space.',
    };
  }
  if (/sqlite_busy|sqlite_locked|database is locked|database is busy/i.test(raw)) {
    return {
      title: 'Local library is busy',
      code: 'DATABASE_BUSY',
      userMessage:
        'Another operation is using the local library. Wait for it to finish, then retry. If it continues, close and reopen Lumen.',
      summary: 'The local database reported a lock or busy condition.',
    };
  }
  if (
    /invalid_api_key|invalid api key|incorrect api key|authentication_error|http\s+(?:status\s+)?401\b|unauthorized/i.test(
      raw
    )
  ) {
    return {
      title: 'Service authentication failed',
      code: 'PROVIDER_AUTH',
      userMessage:
        'The service rejected authentication. Check the selected provider and API key in Settings. If you use a signed-in account, sign in again before retrying.',
      summary: 'The service rejected the supplied authentication.',
    };
  }
  if (
    /insufficient_quota|rate_limit|rate limit|too many requests|http\s+(?:status\s+)?429\b/i.test(
      raw
    )
  ) {
    return {
      title: 'Service usage limit reached',
      code: 'PROVIDER_LIMIT',
      userMessage:
        'The service reported a rate or usage limit. Wait before retrying, and check the selected provider’s usage or billing limits if it continues.',
      summary: 'The service reported a rate or usage limit.',
    };
  }
  if (/http\s+(?:status\s+)?403\b|forbidden|permission_denied/i.test(raw)) {
    return {
      title: 'Service access denied',
      code: 'SERVICE_ACCESS',
      userMessage:
        'The service denied this action. Check that your account, API key and selected model or feature have the required access in Settings.',
      summary: 'The service denied access to the requested operation.',
    };
  }
  if (/http\s+(?:status\s+)?(?:400|404|422)\b|model_not_found|unsupported model/i.test(raw)) {
    return {
      title: 'Service request rejected',
      code: 'SERVICE_REQUEST',
      userMessage:
        'The service could not accept this request. Check the provider, model and service URL in Settings, then retry with a supported configuration.',
      summary: 'The service rejected the request or could not find the requested resource.',
    };
  }
  if (/http\s+(?:status\s+)?5\d{2}\b/i.test(raw)) {
    return {
      title: 'Service temporarily unavailable',
      code: C_NETWORK,
      userMessage:
        'The service returned a server error. Wait a moment and retry. If it continues, check the provider’s service status or your self-hosted server.',
      summary: 'A service returned a server error.',
    };
  }
  if (
    /(?:window|webview).{0,80}(?:not found|failed|already exists|unavailable)|(?:failed|unable).{0,40}(?:window|webview)/i.test(
      raw
    )
  ) {
    return {
      title: 'Window could not open',
      code: 'WINDOW_ERROR',
      userMessage:
        'Lumen could not open or update this window. Retry from the main window. If it continues, close and reopen Lumen.',
      summary: 'A desktop window operation failed.',
    };
  }
  if (
    /invalid configuration|configuration (?:is )?missing|missing api[ _-]?key|api[ _-]?key.{0,60}(?:not configured|not set|required)|no .{0,40}api[ _-]?key/i.test(
      raw
    )
  ) {
    return {
      title: 'Settings need attention',
      code: 'CONFIGURATION',
      userMessage:
        'A required setting is missing or invalid. Open Settings, check the selected provider and its connection or API key, then retry.',
      summary: 'A required configuration value was missing or invalid.',
    };
  }
  if (/\benoent\b|no such file|file not found|directory not found/i.test(raw)) {
    return {
      title: 'File or folder unavailable',
      code: C_FILE,
      userMessage:
        'A required file or folder could not be found. Reconnect the drive or choose an existing location, then retry.',
      summary: 'A file or folder needed for the action was unavailable.',
    };
  }

  // SQLite: only FK misuse gets the “dependency” copy; other constraints are broader DB issues.
  if (lower.includes('foreign key constraint')) {
    return {
      title: 'Could not complete the action',
      userMessage:
        'Something in your library still depends on data we tried to remove. Try again in a moment. If this keeps happening, restart the app and retry.',
      code: C_DATA_CONSTRAINT,
      summary:
        'Data dependency prevented completing the action. Try again after restarting the app.',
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
      summary: 'A database constraint prevented completing the action.',
    };
  }

  if (
    lower.includes('permission denied') ||
    lower.includes('access denied') ||
    lower.includes('eacces') ||
    lower.includes('eperm') ||
    lower.includes('notreadableerror')
  ) {
    return {
      title: 'File access problem',
      userMessage:
        'The app could not read or write a file it needs. Check that your disk is available and that other apps are not locking the same folder.',
      code: C_FILE,
      summary: 'File access was denied when completing the action.',
    };
  }

  if (
    /\boffline\b/.test(lower) ||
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
      summary: 'A network request failed.',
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
      summary: 'Local library update failed.',
    };
  }

  return {
    title: 'Something went wrong',
    userMessage:
      'Lumen could not complete this action. The cause was not identified. Try again once; if it continues, copy the issue details from this error or Help → Diagnostics.',
    code: C_UNKNOWN,
    summary: 'The action failed; no recognized cause was available.',
  };
}

const createdReports = new WeakSet<object>();

function createReport(
  classified: Classification,
  raw: string,
  context?: ErrorContext
): UserFacingError {
  const reference =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
  const time = new Date().toISOString();
  const action = safeAction(context);
  const diagnostic = safeTechnicalSignature(raw);
  const report = Object.freeze({
    title: classified.title,
    userMessage: classified.userMessage,
    code: classified.code,
    reference,
    time,
    ...action,
    diagnostic,
    copyReportText: [
      'Lumen — issue report (safe to share)',
      `Time: ${time}`,
      `Reference: ${reference}`,
      `Code: ${classified.code}`,
      `Action: ${action.action}`,
      ...(action.command ? [`Command: ${action.command}`] : []),
      `Diagnostic: ${diagnostic}`,
      '',
      classified.summary,
      `Guidance: ${classified.userMessage}`,
    ].join('\n'),
  });
  createdReports.add(report);
  return report;
}

/** Safe, bounded report. Arbitrary error bodies are inspected, never copied. */
export function describeUnknownError(reason: unknown, context?: ErrorContext): UserFacingError {
  if (reason && typeof reason === 'object' && createdReports.has(reason))
    return reason as UserFacingError;
  const raw = errorEvidence(reason);
  return createReport(classifyUnknownError(raw, safeAction(context).command), raw, context);
}

export function describeQuotaBlockedError(
  reason: unknown,
  context?: ErrorContext
): UserFacingError | null {
  const raw = errorEvidence(reason);
  const classified = classifyQuotaBlockedError(raw);
  return classified ? createReport(classified, raw, context) : null;
}
