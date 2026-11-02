import { describe, expect, it } from 'vitest';
import {
  MANAGED_SIGNIN_REQUIRED_MESSAGE,
  describeQuotaBlockedError,
  describeUnknownError,
  isManagedSignInRequiredMessage,
  isOAuthFlowSupersededError,
  isQuotaBlockedError,
  parseQuotaBlockedReason,
  shouldOfferCloudSyncRoute,
  userMessageForQuotaReason,
} from './userFacingError.js';

describe('parseQuotaBlockedReason', () => {
  it('extracts reason from quota_blocked backend strings', () => {
    expect(
      parseQuotaBlockedReason('quota_blocked: {"error":"blocked","reason":"subscription_inactive"}')
    ).toBe('subscription_inactive');
  });
});

describe('describeQuotaBlockedError', () => {
  it('maps subscription_inactive to plan copy', () => {
    const described = describeQuotaBlockedError(
      'quota_blocked: {"error":"blocked","reason":"subscription_inactive"}'
    );
    expect(described?.code).toBe('PLAN_LIMIT');
    expect(described?.userMessage).toContain('lumen.app');
  });
});

describe('describeUnknownError', () => {
  it('routes quota_blocked through plan messaging', () => {
    const described = describeUnknownError(
      'quota_blocked: {"error":"blocked","reason":"minutes_exhausted"}'
    );
    expect(described.code).toBe('PLAN_LIMIT');
    expect(described.userMessage).toContain('minutes');
  });

  it('maps missing AssemblyAI server config to actionable cloud AI copy', () => {
    const described = describeUnknownError('recap http 503: {"error":"assemblyai_unconfigured"}');
    expect(described.title).toBe('Cloud AI unavailable');
    expect(described.userMessage).toContain('LUMEN_ASSEMBLYAI_API_KEY');
  });

  it('hides raw cloud AI upstream bodies behind stable recovery copy', () => {
    const raw =
      'recap http 502 Bad Gateway: {"error":"llm_upstream_failed","reason":"model gpt-4.1 does not support response_format","request_id":"private"}';
    const described = describeUnknownError(raw);
    const visible = `${described.title} ${described.userMessage} ${described.copyReportText}`;

    expect(described.code).toBe('NETWORK');
    expect(described.userMessage).toContain('existing recap are safe');
    expect(visible).not.toContain('gpt-4.1');
    expect(visible).not.toContain('response_format');
    expect(visible).not.toContain('request_id');
  });

  // Each error signature must resolve to its stable support code. These codes go
  // into bug reports, so a mis-route sends users (and us) down the wrong path.
  it.each([
    ['speechmatics_unconfigured', 'speechmatics_unconfigured', 'NETWORK'],
    ['invalid credentials', 'sign-in failed: invalid email or password', 'SIGNIN_CREDENTIALS'],
    ['cloud sign-in', 'cloud sign-in did not finish in the browser', 'SIGNIN_CLOUD'],
    ['device removal', 'this device cannot be removed from the device list', 'DEVICE_SETTINGS'],
    ['foreign key', 'FOREIGN KEY constraint failed', 'DATA_CONSTRAINT'],
    ['unique constraint', 'UNIQUE constraint failed: meeting.id', 'DATABASE_ERROR'],
    ['permission denied', 'EACCES: permission denied, open /tmp/x', 'FILE_ACCESS'],
    ['network', 'fetch failed: connection refused', 'NETWORK'],
    ['sqlite', 'rusqlite error: disk I/O error', 'DATABASE_ERROR'],
    [
      'sign-in required for managed cloud',
      'Sign in under Settings → Storage & backup to use transcription and AI with your Lumen plan.',
      'SIGNIN_REQUIRED',
    ],
    ['unrecognized', 'something totally unexpected happened', 'UNEXPECTED'],
  ])('routes %s to code %s', (_label, input, code) => {
    const described = describeUnknownError(input);
    expect(described.code).toBe(code);
    expect(described.userMessage.length).toBeGreaterThan(0);
    expect(described.title.length).toBeGreaterThan(0);
  });

  // LUM-0236: Record has no live caption backend because managed cloud is
  // configured but no session is active. This must read as the same sentence
  // Settings → Transcription already shows for that precondition, carry a code
  // distinct from `SIGNIN_CLOUD` (the OAuth flow itself failing), and never be
  // mistaken for a message that merely mentions the same words in passing.
  it('classifies the sign-in-required precondition with the reused Settings copy, not UNEXPECTED', () => {
    const described = describeUnknownError(
      'Sign in under Settings → Storage & backup to use transcription and AI with your Lumen plan.'
    );
    expect(described.code).toBe('SIGNIN_REQUIRED');
    expect(described.code).not.toBe('UNEXPECTED');
    expect(described.code).not.toBe('SIGNIN_CLOUD');
    expect(describeUnknownError(MANAGED_SIGNIN_REQUIRED_MESSAGE).userMessage).toBe(
      MANAGED_SIGNIN_REQUIRED_MESSAGE
    );
  });

  it('does not classify an unrelated cloud-sync failure as sign-in-required', () => {
    // Contains "cloud & sync" but not "sign in under" — must not false-positive
    // into a message that tells a reachability problem to sign in instead.
    const described = describeUnknownError(
      'Storage & backup could not reach the server: timed out'
    );
    expect(described.code).not.toBe('SIGNIN_REQUIRED');
  });

  it('distinguishes a foreign-key dependency from a generic constraint failure', () => {
    // FK misuse gets the "still depends on data" copy; other constraints are broader.
    expect(describeUnknownError('FOREIGN KEY constraint failed').code).toBe('DATA_CONSTRAINT');
    expect(describeUnknownError('NOT NULL constraint failed').code).toBe('DATABASE_ERROR');
  });

  it('never leaks a filesystem path into any user-facing field', () => {
    const described = describeUnknownError(
      'EACCES: permission denied, open /Users/alice/Library/secret.db'
    );
    const blob = `${described.title} ${described.userMessage} ${described.copyReportText}`;
    expect(blob).not.toContain('/Users/alice');
    expect(described.code).toBe('FILE_ACCESS');
  });

  it('handles Error instances and nullish reasons without throwing', () => {
    expect(describeUnknownError(new Error('network timeout')).code).toBe('NETWORK');
    expect(describeUnknownError(null).code).toBe('UNEXPECTED');
    expect(describeUnknownError(undefined).code).toBe('UNEXPECTED');
  });
});

describe('isManagedSignInRequiredMessage (LUM-0236)', () => {
  // `shouldOfferCloudSyncRoute`'s message-only fallback — an exact match, not
  // a loose substring test, so a plan-limit or vendor-unreachable message
  // never offers the wrong remedy. See `shouldOfferCloudSyncRoute`'s doc
  // comment for why this file has a *different*, substring-based rule for
  // recognising the same sentence in `describeUnknownError`, and which one
  // governs which caller.
  it('is true for the exact shared sentence', () => {
    expect(isManagedSignInRequiredMessage(MANAGED_SIGNIN_REQUIRED_MESSAGE)).toBe(true);
  });

  it('is false for a different refusal reason, even one that also mentions signing in', () => {
    expect(
      isManagedSignInRequiredMessage(
        'Live captions need an active Lumen plan. Claim a free trial or subscribe at lumen.app.'
      )
    ).toBe(false);
  });

  it('is false for null, undefined, and the empty string', () => {
    expect(isManagedSignInRequiredMessage(null)).toBe(false);
    expect(isManagedSignInRequiredMessage(undefined)).toBe(false);
    expect(isManagedSignInRequiredMessage('')).toBe(false);
  });
});

describe('shouldOfferCloudSyncRoute (LUM-0236 review finding 4)', () => {
  it('keys on the typed reason first, regardless of the message text', () => {
    expect(shouldOfferCloudSyncRoute('not_signed_in', 'anything at all')).toBe(true);
  });

  it('never offers the route for a different typed reason, even if the message happens to match', () => {
    // Proves the type overrides the message rather than the other way round —
    // the scenario review finding 4 exists to prevent.
    expect(
      shouldOfferCloudSyncRoute('subscription_inactive', MANAGED_SIGNIN_REQUIRED_MESSAGE)
    ).toBe(false);
  });

  it('falls back to the message comparison only when no reason reached the frontend', () => {
    expect(shouldOfferCloudSyncRoute(null, MANAGED_SIGNIN_REQUIRED_MESSAGE)).toBe(true);
    expect(shouldOfferCloudSyncRoute(undefined, MANAGED_SIGNIN_REQUIRED_MESSAGE)).toBe(true);
    expect(shouldOfferCloudSyncRoute(null, 'Live captions need an active Lumen plan.')).toBe(false);
  });
});

describe('parseQuotaBlockedReason (edge cases)', () => {
  it('returns null when the string is not a quota block', () => {
    expect(parseQuotaBlockedReason('some other error')).toBeNull();
  });
  it('returns null when there is no JSON body', () => {
    expect(parseQuotaBlockedReason('quota_blocked with no json')).toBeNull();
  });
  it('returns null on a malformed JSON body', () => {
    expect(parseQuotaBlockedReason('quota_blocked: {not json')).toBeNull();
  });
  it('returns null when the JSON omits a reason', () => {
    expect(parseQuotaBlockedReason('quota_blocked: {"error":"blocked"}')).toBeNull();
  });
});

describe('isQuotaBlockedError', () => {
  it('is true for a quota_blocked reason string and false otherwise', () => {
    expect(isQuotaBlockedError('quota_blocked: {"reason":"concurrency_limit"}')).toBe(true);
    expect(isQuotaBlockedError('network timeout')).toBe(false);
    expect(isQuotaBlockedError(null)).toBe(false);
  });
});

describe('userMessageForQuotaReason', () => {
  it.each([
    'subscription_inactive',
    'minutes_exhausted',
    'credits_exhausted',
    'concurrency_limit',
    'snapshot_expired',
    'feature_not_in_plan',
  ])('gives distinct, non-empty copy for %s', (reason) => {
    expect(userMessageForQuotaReason(reason).length).toBeGreaterThan(0);
  });
  it('falls back to generic plan copy for an unknown or null reason', () => {
    expect(userMessageForQuotaReason(null)).toContain('Storage & backup');
    expect(userMessageForQuotaReason('brand_new_reason')).toContain('Storage & backup');
  });
  it('maps each known reason to a different message', () => {
    const msgs = [
      'subscription_inactive',
      'minutes_exhausted',
      'credits_exhausted',
      'concurrency_limit',
      'snapshot_expired',
      'feature_not_in_plan',
    ].map(userMessageForQuotaReason);
    expect(new Set(msgs).size).toBe(msgs.length);
  });
});

describe('isOAuthFlowSupersededError', () => {
  it('detects a superseded OAuth attempt (a non-error to swallow) and nothing else', () => {
    expect(isOAuthFlowSupersededError('oauth_flow_superseded by newer attempt')).toBe(true);
    expect(isOAuthFlowSupersededError('sign-in timed out')).toBe(false);
    expect(isOAuthFlowSupersededError(null)).toBe(false);
  });
});
