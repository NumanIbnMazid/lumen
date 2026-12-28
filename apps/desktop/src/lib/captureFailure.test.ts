import { describe, expect, it } from 'vitest';
import {
  RECAP_NEEDS_TRANSCRIPT,
  explainCaptureFailure,
  recoveryFailureMessage,
} from './captureFailure.js';
import { userMessageForQuotaReason } from './userFacingError.js';

describe('explainCaptureFailure', () => {
  /** Synthetic plan-block regression: preserve the durable failure code. */
  it('keeps Pulse and session-detail failure copy identical', () => {
    const explained = explainCaptureFailure({
      code: 'plan_blocked',
      reason: 'subscription_inactive',
    });
    expect(explained.unknown).toBe(false);
    // Not "similar wording" — the identical string, produced by the same
    // function the in-recording banner uses. That is what stops the honesty
    // being destroyed at stop.
    expect(explained.detail).toBe(userMessageForQuotaReason('subscription_inactive'));
    expect(explained.detail).toContain('Claim a free trial or subscribe at lumen.app');
    expect(explained.detail).not.toContain('unexpected');
  });

  it('never renders the generic-unknown copy for a diagnosed failure', () => {
    for (const code of [
      'plan_blocked',
      'no_speech_detected',
      'transcription_unavailable',
      'recording_missing',
      'batch_key_missing',
      'batch_not_run',
    ]) {
      const explained = explainCaptureFailure({ code });
      expect(explained.unknown, code).toBe(false);
      expect(explained.detail.toLowerCase(), code).not.toContain('an unexpected problem');
    }
  });

  it('keeps a genuine unknown branch and admits it plainly', () => {
    for (const failure of [null, undefined, { code: 'something_new_from_a_newer_backend' }]) {
      const explained = explainCaptureFailure(failure);
      expect(explained.unknown).toBe(true);
      // Admits ignorance, does not dress it up, and does not blame the user.
      expect(explained.detail).toContain('did not record why');
      expect(explained.detail).toContain('unchanged');
    }
  });

  it('routes every plan reason through the shared plan copy', () => {
    for (const reason of [
      'subscription_inactive',
      'minutes_exhausted',
      'concurrency_limit',
      'snapshot_expired',
      'feature_not_in_plan',
    ]) {
      expect(explainCaptureFailure({ code: 'plan_blocked', reason }).detail).toBe(
        userMessageForQuotaReason(reason)
      );
    }
  });

  it('falls back to the general plan sentence when the reason is missing or blank', () => {
    expect(explainCaptureFailure({ code: 'plan_blocked', reason: '  ' }).detail).toBe(
      userMessageForQuotaReason(null)
    );
    expect(explainCaptureFailure({ code: 'plan_blocked' }).detail).toBe(
      userMessageForQuotaReason(null)
    );
  });

  it('does not blame the user for a vendor or transport failure', () => {
    const explained = explainCaptureFailure({ code: 'transcription_unavailable' });
    expect(explained.detail).toContain('you can try transcription again');
    expect(explained.headline).toBe('Transcription could not run for this session');
  });

  it('every branch names what happened without implying the recording is lost', () => {
    for (const code of ['plan_blocked', 'no_speech_detected', 'transcription_unavailable']) {
      const explained = explainCaptureFailure({ code });
      expect(explained.headline.length, code).toBeGreaterThan(0);
      expect(explained.detail.toLowerCase(), code).not.toContain('recording was deleted');
    }
  });
});

describe('RECAP_NEEDS_TRANSCRIPT', () => {
  it('states why the recap action is unavailable rather than hiding it silently', () => {
    expect(RECAP_NEEDS_TRANSCRIPT).toContain('recap');
    expect(RECAP_NEEDS_TRANSCRIPT).toContain('transcript');
  });
});

describe('recoveryFailureMessage', () => {
  /**
   * The previous string was "Transcribing from audio did not finish. See the
   * Recap tab for details." — and the Recap tab said "An unexpected problem
   * occurred", so the user was sent to a dead end (confirmed on screen in the
   * session-4 QA run).
   */
  it('states the reason inline instead of redirecting to another tab', () => {
    const msg = recoveryFailureMessage('plan_blocked', 'feature_not_in_plan');
    expect(msg).not.toContain('Recap tab');
    expect(msg).toContain(userMessageForQuotaReason('feature_not_in_plan'));
  });

  it('shows the provider setup when transcription succeeded but the recap failed', () => {
    const msg = recoveryFailureMessage('recap_failed', null, 'Claude Code was not found.');
    expect(msg).toContain('Personal AI');
    expect(msg).not.toContain('Transcribing from audio');
  });

  it('admits ignorance when the backend sent no classification', () => {
    const msg = recoveryFailureMessage(null, null);
    expect(msg).not.toContain('Recap tab');
    expect(msg).toContain('could not tell why');
    expect(msg).toContain('try again');
  });

  it('treats an unrecognised code as unknown rather than as silence', () => {
    const msg = recoveryFailureMessage('code_from_the_future', null);
    expect(msg).toContain('could not tell why');
  });
});
