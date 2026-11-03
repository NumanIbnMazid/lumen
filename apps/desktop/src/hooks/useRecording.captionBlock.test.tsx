// @vitest-environment happy-dom
/**
 * LUM-0174 — the in-session record of a refused capture must survive.
 *
 * Before this fix, a `subscription_inactive` refusal could show the honest plan
 * banner, then one press of `✕` ("Dismiss plan notice") returned the surface to
 * a green dot, a `Live` badge, and *"Captions appear after a few seconds of
 * speech"* even though no text could arrive. The dismiss handler was
 * `liveCaptionsWarning: null`, and that string was the only place the app
 * remembered the refusal.
 *
 * These pin the store contract the Pulse surfaces read from. They are the
 * weakest tier of evidence for this defect on purpose; a live product replay
 * is still required for final acceptance.
 */
import React, { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type EventHandler = (event: { payload: unknown }) => void;
const handlers = new Map<string, EventHandler>();
const invokeCalls: string[] = [];
let activeMeetingId: string | null = null;
let liveBlock: { meetingId: string; reason: string | null; message: string } | null = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    invokeCalls.push(cmd);
    switch (cmd) {
      case 'is_recording_active':
        return Promise.resolve(activeMeetingId != null);
      case 'get_active_meeting_id':
        return Promise.resolve(activeMeetingId);
      case 'get_live_captions_block':
        return Promise.resolve(liveBlock);
      default:
        return Promise.resolve(null);
    }
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((name: string, handler: EventHandler) => {
    handlers.set(name, handler);
    return Promise.resolve(() => handlers.delete(name));
  }),
}));

vi.mock('../lib/globalErrorHandlers.js', async () => {
  const { describeUnknownError } = await import('../lib/userFacingError.js');
  return { presentAppError: vi.fn(), reportAppError: vi.fn(describeUnknownError) };
});
vi.mock('../lib/invokeWithFeedback.js', () => ({
  invokeWithFeedback: vi.fn(async () => ({ ok: true as const, data: undefined })),
}));

import {
  MANAGED_SIGNIN_REQUIRED_MESSAGE,
  userMessageForQuotaReason,
} from '../lib/userFacingError.js';
import { useRecording } from './useRecording.js';

type Snapshot = ReturnType<typeof useRecording>;
let latest: Snapshot | null = null;

function Probe() {
  const recording = useRecording();
  React.useEffect(() => {
    latest = recording;
  });
  latest = recording;
  return null;
}

async function flush() {
  await new Promise<void>((r) => setTimeout(r, 0));
}

describe('useRecording — a refusal is the backend’s to clear (LUM-0174)', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(async () => {
    handlers.clear();
    invokeCalls.length = 0;
    latest = null;
    activeMeetingId = null;
    liveBlock = null;
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
    await act(async () => {
      root.render(<Probe />);
      await flush();
    });
  });

  afterEach(async () => {
    await act(async () => {
      root.unmount();
      await flush();
    });
    container.remove();
  });

  async function emit(name: string, payload: unknown) {
    await act(async () => {
      handlers.get(name)?.({ payload });
      await flush();
    });
  }

  it('turns a plan refusal into the copy the user reads, with its remedy', async () => {
    await emit('live-captions-blocked', {
      meetingId: 'm-1',
      reason: 'subscription_inactive',
      message: 'quota_blocked: {"error":"blocked","reason":"subscription_inactive"}',
    });
    expect(latest?.liveCaptionsWarning).toBe(userMessageForQuotaReason('subscription_inactive'));
    expect(latest?.liveCaptionsWarning).toContain('lumen.app');
    // The typed cause is carried too (LUM-0236 review finding 4) — a surface
    // keys route decisions on this, not on comparing message text.
    expect(latest?.liveCaptionsBlockedReason).toBe('subscription_inactive');
    expect(latest?.liveCaptionsWarningDismissed).toBe(false);
  });

  it('explains missing personal transcription setup without a recording failure', async () => {
    await emit('live-captions-blocked', {
      meetingId: 'synthetic-setup',
      reason: 'no_live_transcription_key',
      message: 'LIVE_CAPTIONS_NOT_CONFIGURED:soniox',
    });
    expect(latest?.liveCaptionsBlockedReason).toBe('no_live_transcription_key');
    expect(latest?.liveCaptionsWarning).toContain('Soniox');
    expect(latest?.liveCaptionsWarning).toContain('Settings');
    expect(latest?.liveCaptionsWarning).not.toMatch(/plan|billing/i);
    expect(latest?.error).toBeNull();
  });

  it('keeps streaming failures specific without rendering raw private payloads', async () => {
    await emit('transcription-error', 'HTTP 401 synthetic private transcript and key-example');
    expect(latest?.liveCaptionsWarning).toContain('authentication');
    expect(latest?.liveCaptionsWarning).not.toContain('synthetic private');
    expect(latest?.error).toBeNull();
    await emit('recording-finalize-failed', {
      meetingId: 'synthetic-setup',
      message: 'ENOSPC /synthetic/private',
    });
    expect(latest?.error).toContain('Could not save the recording');
    expect(latest?.error).not.toContain('/synthetic/private');
  });

  it('hides the banner on dismiss but keeps the reason', async () => {
    await emit('live-captions-blocked', { meetingId: 'm-1', reason: 'subscription_inactive' });
    const before = latest?.liveCaptionsWarning;
    const reasonBefore = latest?.liveCaptionsBlockedReason;
    await act(async () => {
      latest?.dismissLiveCaptionsWarning();
      await flush();
    });
    expect(latest?.liveCaptionsWarningDismissed).toBe(true);
    // The regression this whole ticket exists for: the reason must still be here,
    // so the caption panel and the capture strip keep telling the truth.
    expect(latest?.liveCaptionsWarning).toBe(before);
    // The typed cause is not the user's to delete either.
    expect(latest?.liveCaptionsBlockedReason).toBe(reasonBefore);
  });

  it('re-raises the banner when a fresh refusal arrives after a dismissal', async () => {
    await emit('live-captions-blocked', { meetingId: 'm-1', reason: 'subscription_inactive' });
    await act(async () => {
      latest?.dismissLiveCaptionsWarning();
      await flush();
    });
    await emit('live-captions-blocked', { meetingId: 'm-1', reason: 'minutes_exhausted' });
    expect(latest?.liveCaptionsWarningDismissed).toBe(false);
    expect(latest?.liveCaptionsWarning).toBe(userMessageForQuotaReason('minutes_exhausted'));
  });

  it('keeps every terminal kick-off message instead of deleting it', async () => {
    // Rust writes these sentences for a user to read; the old handler nulled the
    // warning for every status that was not `waiting`, so none of them arrived.
    const terminal = [
      ['abandoned', 'Live captions did not start: another recording is still active.'],
      ['abandoned', 'Live captions were not started — the recording had already stopped.'],
      ['not_configured', 'Live captions are not configured.'],
    ] as const;
    for (const [status, message] of terminal) {
      await emit('live-captions-kickoff-state', { meetingId: 'm-1', status, message });
      expect(latest?.liveCaptionsWarning).toBe(message);
      // This channel never carries a typed reason (LUM-0236 review finding 4) —
      // a stale one from an earlier `live-captions-blocked` must not survive.
      expect(latest?.liveCaptionsBlockedReason).toBeNull();
    }
  });

  it('humanises a raw quota envelope arriving on the kick-off channel', async () => {
    await emit('live-captions-kickoff-state', {
      meetingId: 'm-1',
      status: 'failed',
      message: 'quota_blocked: {"error":"blocked","reason":"concurrency_limit"}',
    });
    expect(latest?.liveCaptionsWarning).toBe(userMessageForQuotaReason('concurrency_limit'));
    expect(latest?.liveCaptionsWarning).not.toContain('quota_blocked');
  });

  it('names the sign-in precondition with the same sentence Settings shows (LUM-0236)', async () => {
    await emit('live-captions-blocked', {
      meetingId: 'm-1',
      reason: 'not_signed_in',
      message:
        'Sign in under Settings → Storage & backup to use transcription and AI with your Lumen plan.',
    });
    expect(latest?.liveCaptionsWarning).toBe(MANAGED_SIGNIN_REQUIRED_MESSAGE);
    // The type a surface should key its route decision on (review finding 4) —
    // not a comparison against the message text.
    expect(latest?.liveCaptionsBlockedReason).toBe('not_signed_in');
    expect(latest?.liveCaptionsWarningDismissed).toBe(false);
  });

  it('does not blame the plan for a non-plan failure', async () => {
    await emit('live-captions-blocked', {
      meetingId: 'm-1',
      reason: null,
      message: 'Live captions could not start, so this session is recording audio only.',
    });
    expect(latest?.liveCaptionsWarning).toBe(
      'Live captions could not start, so this session is recording audio only.'
    );
    expect(latest?.liveCaptionsBlockedReason).toBeNull();
  });

  it('does not let a stale sign-in reason survive an untyped kick-off message', async () => {
    // The same-tick transient `shouldOfferCloudSyncRoute`'s doc comment
    // describes, reproduced directly: a `not_signed_in` block followed by the
    // kick-off channel's own untyped `failed` message for the same attempt
    // must not leave the earlier typed reason attached to the new message.
    await emit('live-captions-blocked', {
      meetingId: 'm-1',
      reason: 'not_signed_in',
      message: MANAGED_SIGNIN_REQUIRED_MESSAGE,
    });
    expect(latest?.liveCaptionsBlockedReason).toBe('not_signed_in');
    await emit('live-captions-kickoff-state', {
      meetingId: 'm-1',
      status: 'failed',
      message: 'Live captions could not start, so this session is recording audio only.',
    });
    expect(latest?.liveCaptionsBlockedReason).toBeNull();
  });

  it('clears only when captions actually start', async () => {
    await emit('live-captions-blocked', { meetingId: 'm-1', reason: 'subscription_inactive' });
    await emit('live-captions-kickoff-state', {
      meetingId: 'm-1',
      status: 'started',
      message: 'Live captions started.',
    });
    expect(latest?.liveCaptionsWarning).toBeNull();
    expect(latest?.liveCaptionsBlockedReason).toBeNull();
  });

  it('recovers a refusal it never saw the event for', async () => {
    // A Pulse webview that reloaded, or one cold-started after the kick-off had
    // already failed, gets no replay of `live-captions-blocked`. It asks instead.
    activeMeetingId = 'm-2';
    liveBlock = {
      meetingId: 'm-2',
      reason: 'snapshot_expired',
      message: 'quota_blocked: {"error":"blocked","reason":"snapshot_expired"}',
    };
    await act(async () => {
      root.unmount();
      await flush();
    });
    root = createRoot(container);
    await act(async () => {
      root.render(<Probe />);
      await flush();
    });
    expect(invokeCalls).toContain('get_live_captions_block');
    expect(latest?.liveCaptionsWarning).toBe(userMessageForQuotaReason('snapshot_expired'));
    // The poll-recovery path routes through `setLiveCaptionsBlocked` too, so
    // it carries the typed reason exactly like the live event does.
    expect(latest?.liveCaptionsBlockedReason).toBe('snapshot_expired');
  });

  // A dedicated remount/reconcile case for `not_signed_in` was tried and
  // dropped: `get_live_captions_block`'s payload reaches the UI through the
  // exact same `setLiveCaptionsBlocked` call the event-driven test above
  // already exercises for this reason (`LiveCaptionBlock` carries `reason`
  // structurally either way), and the reconcile mechanism itself is already
  // proven, for a different reason value, by the test directly above this
  // comment. Duplicating it would only have coupled a new test to this
  // suite's shared module-singleton store outliving `afterEach` between
  // tests — a pre-existing characteristic of this file, not something to
  // paper over with meeting-id gymnastics in one new test.
});
