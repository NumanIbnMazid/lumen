// @vitest-environment happy-dom
import { StrictMode, act, createElement, useLayoutEffect, useMemo } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  isUnknownSpeakerLabel,
  speakerCaptionName,
  speakerChipLabel,
  speakerIdentityGapLabel,
  speakerNumberingOrder,
} from '../lib/speakerDisplay.js';
import {
  publishedSpeakerNumberingOrder,
  resetSpeakerNumberingSourceForTests,
} from '../lib/speakerNumberingSource.js';
import {
  speakerLabelsFingerprint,
  stableSpeakerChromeForOrder,
} from '../lib/stableSpeakerChrome.js';
import { type Sentence, markSpeakerContinuations } from '../lib/transcript.js';
import { projectTranscriptParagraphs } from '../lib/transcriptParagraphs.js';
import { mergeVoiceTagOrder, voiceTagForSpeaker } from '../lib/voiceTag.js';
import {
  type Speaker,
  buildSpeakerContinuationMap,
  buildSpeakerNameMap,
  projectSpeakersForDisplay,
  speakerIsProvisional,
  speakerIsResting,
  speakerListsEqual,
  speakerRecognitionStatus,
  useSpeakers,
} from './useSpeakers.js';
import {
  resetStickySpeakerNumberingForTests,
  useStickySpeakerNumbering,
} from './useStickySpeakerNumbering.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type SpeakerEventHandler = (event: { payload: string }) => void;
type SpeakerRequest = {
  meetingId: string;
  resolve: (rows: Speaker[]) => void;
  promise: Promise<Speaker[]>;
};

const speakerRequests: SpeakerRequest[] = [];
const speakerHandlers = new Map<string, SpeakerEventHandler[]>();
const speakerListenAttempts = new Map<string, number>();
const speakerRejectRemaining = new Map<string, number>();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((command: string, args?: Record<string, unknown>) => {
    if (command !== 'speakers_list') return Promise.resolve(undefined);
    let resolve!: (rows: Speaker[]) => void;
    const promise = new Promise<Speaker[]>((next) => {
      resolve = next;
    });
    speakerRequests.push({
      meetingId: String(args?.meeting_id ?? args?.meetingId ?? ''),
      resolve,
      promise,
    });
    return promise;
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: SpeakerEventHandler) => {
    const attempt = (speakerListenAttempts.get(event) ?? 0) + 1;
    speakerListenAttempts.set(event, attempt);
    const remaining = speakerRejectRemaining.get(event) ?? 0;
    if (remaining > 0) {
      speakerRejectRemaining.set(event, remaining - 1);
      return Promise.reject(new Error(`synthetic ${event} registration failure`));
    }
    const handlers = speakerHandlers.get(event) ?? [];
    handlers.push(handler);
    speakerHandlers.set(event, handlers);
    return Promise.resolve(() => {
      const index = handlers.indexOf(handler);
      if (index >= 0) handlers.splice(index, 1);
    });
  }),
}));

function mk(
  id: string,
  opts: {
    label?: string;
    name?: string | null;
    match?: string | null;
    voiceProfileId?: string | null;
  } = {}
): Speaker {
  return {
    id,
    meeting_id: 'm1',
    label: opts.label ?? id,
    name: opts.name ?? null,
    voice_profile_id: opts.voiceProfileId ?? null,
    match_source: opts.match ?? 'unknown',
  };
}

describe('speakerListsEqual', () => {
  it('returns true for the same reference', () => {
    const list: Speaker[] = [mk('a')];
    expect(speakerListsEqual(list, list)).toBe(true);
  });

  it('returns true for structurally identical clones', () => {
    const a: Speaker[] = [mk('a', { label: 'S1', name: 'Alex' })];
    const b: Speaker[] = [mk('a', { label: 'S1', name: 'Alex' })];
    expect(speakerListsEqual(a, b)).toBe(true);
  });

  it('detects length difference', () => {
    expect(speakerListsEqual([mk('a')], [mk('a'), mk('b')])).toBe(false);
  });

  it('detects id reorder (positional comparison is intentional)', () => {
    const a: Speaker[] = [mk('a'), mk('b')];
    const b: Speaker[] = [mk('b'), mk('a')];
    expect(speakerListsEqual(a, b)).toBe(false);
  });

  it('detects name edit', () => {
    const a: Speaker[] = [mk('a', { name: 'Alex' })];
    const b: Speaker[] = [mk('a', { name: 'Alexandra' })];
    expect(speakerListsEqual(a, b)).toBe(false);
  });

  it('detects label change', () => {
    const a: Speaker[] = [mk('a', { label: 'S1' })];
    const b: Speaker[] = [mk('a', { label: 'S2' })];
    expect(speakerListsEqual(a, b)).toBe(false);
  });

  it('detects match_source change (auto -> manual)', () => {
    const a: Speaker[] = [mk('a', { match: 'auto' })];
    const b: Speaker[] = [mk('a', { match: 'manual' })];
    expect(speakerListsEqual(a, b)).toBe(false);
  });

  it('detects a newly linked voice profile', () => {
    const before: Speaker[] = [mk('a', { name: 'Rashid', match: 'voice_library' })];
    const after: Speaker[] = [
      mk('a', { name: 'Rashid', match: 'voice_library', voiceProfileId: 'profile-known' }),
    ];
    expect(speakerListsEqual(before, after)).toBe(false);
  });

  it('treats matchSource (camel) and match_source (snake) as equivalent fallbacks', () => {
    const a: Speaker[] = [{ ...mk('a'), match_source: 'auto', matchSource: 'auto' }];
    const b: Speaker[] = [{ ...mk('a'), match_source: 'auto' }];
    expect(speakerListsEqual(a, b)).toBe(true);
  });

  it('does not swallow a changed field inside a conflicting alias pair', () => {
    const before: Speaker[] = [
      { ...mk('a'), match_source: 'provisional', matchSource: 'voice_library' },
    ];
    const after: Speaker[] = [{ ...mk('a'), match_source: 'manual', matchSource: 'voice_library' }];
    expect(speakerListsEqual(before, after)).toBe(false);
  });

  it('treats undefined name as equivalent to null name', () => {
    const a: Speaker[] = [{ ...mk('a'), name: null }];
    const b: Speaker[] = [{ ...mk('a'), name: null as string | null }];
    expect(speakerListsEqual(a, b)).toBe(true);
  });

  it('empty lists are equal', () => {
    expect(speakerListsEqual([], [])).toBe(true);
  });
});

describe('speakerRecognitionStatus', () => {
  it('maps the backend `voice_library` auto value to `auto` (LUM-0025)', () => {
    // Regression: the hook previously only checked for `auto`, so
    // auto-recognized speakers (written as `voice_library` by the Rust identity
    // lattice) rendered as `unknown` and users could not tell which
    // attributions were machine guesses to double-check.
    expect(speakerRecognitionStatus('voice_library')).toBe('auto');
  });

  it('maps the legacy `auto` value to `auto`', () => {
    expect(speakerRecognitionStatus('auto')).toBe('auto');
  });

  it('maps `manual` to `manual`', () => {
    expect(speakerRecognitionStatus('manual')).toBe('manual');
  });

  it('is case-insensitive', () => {
    expect(speakerRecognitionStatus('Voice_Library')).toBe('auto');
    expect(speakerRecognitionStatus('MANUAL')).toBe('manual');
  });

  it('falls back to `unknown` for null/undefined/other', () => {
    expect(speakerRecognitionStatus(null)).toBe('unknown');
    expect(speakerRecognitionStatus(undefined)).toBe('unknown');
    expect(speakerRecognitionStatus('speechmatics_live')).toBe('unknown');
  });
});

describe('speakerIsProvisional', () => {
  it('recognises the backend startup-hypothesis marker in either wire casing', () => {
    expect(speakerIsProvisional(mk('a', { match: 'provisional' }))).toBe(true);
    expect(
      speakerIsProvisional({ ...mk('b'), match_source: 'unknown', matchSource: 'PROVISIONAL' })
    ).toBe(true);
  });

  it('keeps normal anonymous, recognised, and manual speakers visible', () => {
    expect(speakerIsProvisional(mk('a', { match: 'unknown' }))).toBe(false);
    expect(speakerIsProvisional(mk('b', { match: 'voice_library' }))).toBe(false);
    expect(speakerIsProvisional(mk('c', { match: 'manual' }))).toBe(false);
  });

  it('fails closed for conflicting aliases in either order', () => {
    expect(
      speakerIsProvisional({
        ...mk('a'),
        match_source: ' provisional ',
        matchSource: 'VOICE_LIBRARY',
      })
    ).toBe(true);
    expect(
      speakerIsProvisional({ ...mk('b'), match_source: 'manual', matchSource: ' provisional ' })
    ).toBe(true);
    expect(
      speakerIsProvisional({
        ...mk('c'),
        match_source: ' Voice_Library ',
        matchSource: 'voice_library',
      })
    ).toBe(false);
  });
});

describe('a resting speaker (LUM-0329)', () => {
  const at = (speaker: Speaker, createdAt: number): Speaker => ({
    ...speaker,
    created_at: createdAt,
  });

  it('is kept off the list like a provisional one, in either wire casing', () => {
    expect(speakerIsResting(mk('a', { match: 'resting' }))).toBe(true);
    expect(speakerIsProvisional(mk('a', { match: 'resting' }))).toBe(true);
    expect(speakerIsResting(mk('b', { match: 'RESTING' }))).toBe(true);
    expect(speakerIsResting({ ...mk('b'), match_source: 'Resting', matchSource: 'resting' })).toBe(
      true
    );
    expect(speakerIsResting(mk('c', { match: 'provisional' }))).toBe(false);
    expect(speakerIsResting(mk('d', { match: 'unknown' }))).toBe(false);
    // Conflicting aliases fail closed as provisional: hidden, with no place held.
    const conflicted = { ...mk('e'), match_source: 'resting', matchSource: 'unknown' };
    expect(speakerIsResting(conflicted)).toBe(false);
    expect(speakerIsProvisional(conflicted)).toBe(true);
  });

  it('keeps its place in the numbering while it is off the list', () => {
    const projection = projectSpeakersForDisplay([
      at(mk('never-numbered', { match: 'provisional' }), 5),
      at(mk('first'), 10),
      at(mk('resting', { match: 'resting' }), 20),
      at(mk('third', { name: 'Rina', match: 'manual' }), 30),
      at(mk('fourth'), 40),
    ]);

    expect(projection.speakers.map((speaker) => speaker.id)).toEqual(['first', 'third', 'fourth']);
    expect(projection.provisionalSpeakerIds).toEqual(new Set(['never-numbered', 'resting']));
    // The one that never had a number holds no place; the resting one holds the second.
    expect(projection.numberingOrder).toEqual(['first', 'resting', 'third', 'fourth']);

    const name = (id: string) =>
      speakerCaptionName(id, projection.speakerMap, projection.numberingOrder);
    expect(name('first')).toBe('Speaker 1');
    expect(name('fourth')).toBe('Speaker 4');
    expect(name('third')).toBe('Rina');
    expect(name('resting')).toBe(speakerIdentityGapLabel('unpromoted'));
    expect(name('never-numbered')).toBe(speakerIdentityGapLabel('unpromoted'));
  });

  it('with nobody resting the numbering runs over the speakers on show, as before', () => {
    const projection = projectSpeakersForDisplay([
      at(mk('b'), 20),
      at(mk('hidden', { match: 'provisional' }), 15),
      at(mk('a'), 10),
    ]);
    expect(projection.numberingOrder).toEqual(['a', 'b']);
  });
});

describe('buildSpeakerNameMap (the label policy `useSpeakers` actually applies)', () => {
  it('prints assigned names and leaves unnamed non-provisional rows to "Speaker N"', () => {
    const map = buildSpeakerNameMap([
      mk('a', { name: 'Rashid', match: 'voice_library' }),
      mk('b', { match: 'unknown' }),
      mk('c', { name: '   ', match: 'manual' }),
    ]);
    expect(map.get('a')).toBe('Rashid');
    // Absent, so `speakerCaptionName` falls through to positional numbering.
    expect(map.has('b')).toBe(false);
    expect(map.has('c')).toBe(false);
  });

  it('collapses every provisional cluster onto the shared sentinel (LUM-0128/0129)', () => {
    const map = buildSpeakerNameMap([
      mk('p1', { match: 'provisional' }),
      mk('p2', { match: 'PROVISIONAL' }),
    ]);
    // The `unpromoted` entry, not `unattributed`. These assertions read
    // `UNKNOWN_SPEAKER_LABEL` until 2026-08-08 and passed for the wrong reason:
    // that constant is the label for "no voice at all", and a provisional
    // cluster is a voice the engine has heard and cannot vouch for. Both entries
    // hold the same words today, so this is not a behaviour change — it is the
    // assertion naming the entry this code path is supposed to use, so it keeps
    // testing the right thing if the copy ever diverges.
    expect(map.get('p1')).toBe(speakerIdentityGapLabel('unpromoted'));
    expect(map.get('p2')).toBe(speakerIdentityGapLabel('unpromoted'));
  });

  it('keeps the sentinel inside the set the voice tag gates on', () => {
    // `TranscriptSentenceRow` shows the LUM-0134 marker only when
    // `isUnknownSpeakerLabel(speakerName)`. That predicate is now set membership
    // over the identity-gap label table, so this passes for any words the
    // `unpromoted` entry holds — which is the guarantee that matters: an
    // unpromoted row keeps its voice tag through a copy change. Before the
    // table, the predicate was equality with one constant and this test was the
    // only thing standing between a copy edit and every unpromoted row losing
    // the marker that distinguishes two live speakers.
    const value = buildSpeakerNameMap([mk('p', { match: 'provisional' })]).get('p') ?? '';
    expect(isUnknownSpeakerLabel(value)).toBe(true);
  });

  it('LUM-0154: a provisional cluster is never promoted, however much speech it holds', () => {
    // A provisional cluster is not identity evidence; numbering it can split a
    // visible person or invent a participant.
    const map = buildSpeakerNameMap([mk('loud', { match: 'provisional', name: null })]);
    expect(map.get('loud')).toBe(speakerIdentityGapLabel('unpromoted'));
  });

  it('never publishes a durable name that only echoes the raw diarization label', () => {
    const projection = projectSpeakersForDisplay([
      mk('durable-anonymous', {
        label: 'provider-speaker-7',
        name: ' Provider-Speaker-7 ',
        match: 'local_acoustic',
      }),
    ]);

    expect(projection.speakerMap.has('durable-anonymous')).toBe(false);
    expect(
      speakerCaptionName('durable-anonymous', projection.speakerMap, ['durable-anonymous'])
    ).toBe('Speaker 1');
    const railSpeaker = projection.speakers[0];
    expect(railSpeaker && speakerChipLabel(railSpeaker, ['durable-anonymous'])).toBe('Speaker 1');
    expect([...projection.speakerMap.values()]).not.toContain('provider-speaker-7');
  });
});

describe('projectSpeakersForDisplay', () => {
  it('projects the production voice_library shape as a durable recognised identity', () => {
    const provisional = projectSpeakersForDisplay([
      mk('known-returning', { match: 'provisional' }),
    ]);
    const projection = projectSpeakersForDisplay([
      mk('known-returning', {
        name: 'Rashid',
        match: 'voice_library',
        voiceProfileId: 'profile-known',
      }),
    ]);

    expect(projection.speakers.map((speaker) => speaker.id)).toEqual(['known-returning']);
    expect(projection.provisionalSpeakerIds).toEqual(new Set());
    expect(projection.speakerMap.get('known-returning')).toBe('Rashid');
    expect(projection.speakerStatusMap.get('known-returning')).toBe('auto');

    // The stable main/Pulse renderers fingerprint the durable rail. Production
    // recognition moves this id from the anonymous provisional set into that
    // rail, so the label/status repair cannot be trapped behind a stale memo.
    expect(speakerLabelsFingerprint(provisional.speakers)).not.toBe(
      speakerLabelsFingerprint(projection.speakers)
    );

    const chrome = stableSpeakerChromeForOrder(
      ['known-returning'],
      projection.speakerMap,
      projection.speakerStatusMap
    );
    expect(chrome.speakerName('known-returning')).toBe('Rashid');
    expect(chrome.speakerMetaTitle('known-returning')).toBe('Recognised voice');
    expect(chrome.speakerMetaTitle('known-returning')).not.toBe('Unidentified speaker');
  });

  it('uses one saved profile as canonical continuation identity across cluster ids', () => {
    const projection = projectSpeakersForDisplay([
      mk('cluster-a', {
        name: 'Known person',
        match: 'voice_library',
        voiceProfileId: 'profile-known',
      }),
      mk('cluster-b', {
        name: 'Known person',
        match: 'voice_library',
        voiceProfileId: 'profile-known',
      }),
    ]);

    expect(projection.speakerContinuationMap.get('cluster-a')).toBe('profile:profile-known');
    expect(projection.speakerContinuationMap.get('cluster-b')).toBe('profile:profile-known');
  });

  it('keeps same-name people separate without shared profile evidence', () => {
    const map = buildSpeakerContinuationMap([
      mk('cluster-a', { name: 'Alex', match: 'manual', voiceProfileId: 'profile-a' }),
      mk('cluster-b', { name: 'Alex', match: 'manual', voiceProfileId: 'profile-b' }),
      mk('cluster-c', { name: 'Alex', match: 'manual' }),
    ]);

    expect(new Set(map.values()).size).toBe(3);
  });

  /**
   * Models the real shape behind the saved-meeting "repeated header" report
   * (native observation, 2026-08-19: a 12-minute, 10-speaker session where one
   * continuous speaker's name repeated on every row instead of merging into
   * one paragraph). The backend's own cross-cluster guard
   * (`db/mod.rs::meeting_voice_profile_claimed_by_other_speaker`, "GUARD 1")
   * deliberately refuses to link a second diarization cluster to a
   * `voice_profile_id` another cluster in the same meeting already holds — its
   * own comment names the result: "two distinct voices share a display name."
   * That is a real, reachable row shape, not a hypothetical one.
   *
   * `speakerMap` (what the reader sees) shows one name for both clusters here.
   * `speakerContinuationMap` (what paragraph grouping trusts) must not, because
   * nothing in this snapshot proves the second cluster is the first one's
   * owner — only that the two rows happen to render the same string. Folding
   * them together would be exactly the welding this map exists to prevent, so
   * this pins today's correct, conservative answer rather than papering over
   * the visible repeat with a name comparison.
   */
  it('keeps two clusters the backend never linked apart, even though both display the same recognised name', () => {
    const rows = [
      mk('cluster-gh-1', {
        name: 'Gitlab Host',
        match: 'voice_library',
        voiceProfileId: 'profile-gitlab-host',
      }),
      // Re-identified later in the same meeting and named from the same
      // acoustic match, but the link was refused because cluster-gh-1
      // already claims profile-gitlab-host in this meeting (GUARD 1) — so
      // this row carries the name without the identity link.
      mk('cluster-gh-2', { name: 'Gitlab Host', match: 'manual', voiceProfileId: null }),
    ];
    const projection = projectSpeakersForDisplay(rows);

    expect(projection.speakerMap.get('cluster-gh-1')).toBe('Gitlab Host');
    expect(projection.speakerMap.get('cluster-gh-2')).toBe('Gitlab Host');
    expect(projection.speakerContinuationMap.get('cluster-gh-1')).toBe(
      'profile:profile-gitlab-host'
    );
    expect(projection.speakerContinuationMap.get('cluster-gh-2')).toBe('speaker:cluster-gh-2');
    expect(projection.speakerContinuationMap.get('cluster-gh-1')).not.toBe(
      projection.speakerContinuationMap.get('cluster-gh-2')
    );
  });

  it('reproduces the saved-tab symptom end to end: same rendered name, four rows, two headers', () => {
    const rows = [
      mk('cluster-gh-1', {
        name: 'Gitlab Host',
        match: 'voice_library',
        voiceProfileId: 'profile-gitlab-host',
      }),
      mk('cluster-gh-2', { name: 'Gitlab Host', match: 'manual', voiceProfileId: null }),
    ];
    const { speakerContinuationMap } = projectSpeakersForDisplay(rows);

    const row = (id: string, speakerId: string, startMs: number): Sentence => ({
      id,
      turnKey: id,
      speakerId,
      startMs,
      endMs: startMs + 4_000,
      text: `${id} text.`,
      speakerUpdatedAt: null,
      speakerUpdateReason: null,
      isComplete: true,
    });
    // Mirrors the native observation's timestamps: 00:34/00:41 on the first
    // cluster, then 00:46/00:56 on the re-identified one, every row rendering
    // "Gitlab Host" — this is `LiveTranscript.tsx`'s own wiring
    // (`markSpeakerContinuations` then `projectTranscriptParagraphs`, both fed
    // `speakerContinuationMap`), not a stand-in for it.
    const sentences = [
      row('turn-1', 'cluster-gh-1', 34_000),
      row('turn-2', 'cluster-gh-1', 41_000),
      row('turn-3', 'cluster-gh-2', 46_000),
      row('turn-4', 'cluster-gh-2', 56_000),
    ];
    const marked = markSpeakerContinuations(sentences, speakerContinuationMap);
    const paragraphs = projectTranscriptParagraphs(marked, speakerContinuationMap);

    // Today's correct answer given an unlinked backend row: two headers, not
    // one. If the backend ever starts linking a returning cluster to the
    // profile it already claims in-meeting, this drops to one paragraph and
    // this assertion must move with it — not be loosened here to hide the gap.
    expect(paragraphs).toHaveLength(2);
    expect(paragraphs.map((paragraph) => paragraph.lines.length)).toEqual([2, 2]);
  });

  it('does not trust profile identity carried by a provisional row', () => {
    const map = buildSpeakerContinuationMap([
      mk('provisional-a', {
        name: 'Known person',
        match: 'provisional',
        voiceProfileId: 'profile-known',
      }),
      mk('known-b', {
        name: 'Known person',
        match: 'voice_library',
        voiceProfileId: 'profile-known',
      }),
    ]);

    expect(map.get('provisional-a')).toBe('speaker:provisional-a');
    expect(map.get('known-b')).toBe('profile:profile-known');
  });

  it('keeps reconnect-scoped provisional owners separate when every raw identity field matches', () => {
    const map = buildSpeakerContinuationMap([
      mk('epoch-one:opaque-cluster', {
        name: 'provider-speaker-7',
        match: 'provisional',
        voiceProfileId: 'provider-speaker-7',
        label: 'provider-speaker-7',
      }),
      mk('epoch-two:opaque-cluster', {
        name: 'provider-speaker-7',
        match: 'provisional',
        voiceProfileId: 'provider-speaker-7',
        label: 'provider-speaker-7',
      }),
    ]);

    expect(map.get('epoch-one:opaque-cluster')).toBe('speaker:epoch-one:opaque-cluster');
    expect(map.get('epoch-two:opaque-cluster')).toBe('speaker:epoch-two:opaque-cluster');
    expect(new Set(map.values()).size).toBe(2);
    expect([...map.values()]).not.toContain('profile:provider-speaker-7');
  });

  it('does not trust an unreachable profile-linked provisional shape as identity', () => {
    const projection = projectSpeakersForDisplay([
      mk('invalid-provisional-profile', {
        name: 'Rashid',
        match: 'provisional',
        voiceProfileId: 'profile-known',
      }),
    ]);

    expect(projection.speakers).toEqual([]);
    expect(projection.provisionalSpeakerIds).toEqual(new Set(['invalid-provisional-profile']));
    expect(projection.speakerMap.get('invalid-provisional-profile')).toBe(
      speakerIdentityGapLabel('unpromoted')
    );
    expect(projection.speakerStatusMap.get('invalid-provisional-profile')).toBe('unknown');
  });

  it('fails a conflicting named/profile alias shape closed across every display channel', () => {
    for (const speaker of [
      {
        ...mk('conflict-a', {
          name: 'Known person',
          match: 'provisional',
          voiceProfileId: 'profile-known',
        }),
        matchSource: 'voice_library',
      },
      {
        ...mk('conflict-b', {
          name: 'Known person',
          match: 'voice_library',
          voiceProfileId: 'profile-known',
        }),
        matchSource: 'provisional',
      },
    ]) {
      const projection = projectSpeakersForDisplay([speaker]);
      expect(projection.speakers).toEqual([]);
      expect(projection.provisionalSpeakerIds).toEqual(new Set([speaker.id]));
      expect(projection.speakerMap.get(speaker.id)).toBe(speakerIdentityGapLabel('unpromoted'));
      expect(projection.speakerStatusMap.get(speaker.id)).toBe('unknown');
      expect(projection.speakerContinuationMap.get(speaker.id)).toBe(`speaker:${speaker.id}`);
      expect([...projection.speakerContinuationMap.values()]).not.toContain(
        'profile:profile-known'
      );
    }
  });

  it('keeps a sparse provisional voice eligible for one stable tag but outside the rail', () => {
    const sparse = mk('opaque-cluster', {
      label: 'provider-speaker-7',
      match: 'provisional',
    });

    const first = projectSpeakersForDisplay([sparse]);
    const refreshed = projectSpeakersForDisplay([{ ...sparse }]);
    const firstTagOrder = mergeVoiceTagOrder([], ['opaque-cluster'], first.provisionalSpeakerIds);
    const refreshedTagOrder = mergeVoiceTagOrder(
      firstTagOrder,
      ['opaque-cluster'],
      refreshed.provisionalSpeakerIds
    );

    expect(first.speakers).toEqual([]);
    expect(first.provisionalSpeakerIds).toEqual(new Set(['opaque-cluster']));
    expect(refreshed.provisionalSpeakerIds).toEqual(first.provisionalSpeakerIds);
    expect(first.speakerMap.get('opaque-cluster')).toBe(speakerIdentityGapLabel('unpromoted'));
    expect(voiceTagForSpeaker('opaque-cluster', firstTagOrder)).toBe('A');
    expect(voiceTagForSpeaker('opaque-cluster', refreshedTagOrder)).toBe('A');
    expect([...first.speakerMap.values()]).not.toContain('provider-speaker-7');
  });

  it('creates neither a rail entry nor a name for an ambiguous keyless observation', () => {
    const keylessProjection = projectSpeakersForDisplay([]);
    const paddedProjection = projectSpeakersForDisplay([
      mk('ambiguous-local', {
        label: 'provider-speaker-7',
        name: 'provider-speaker-7',
        match: 'provisional',
      }),
    ]);

    expect(keylessProjection.speakers).toEqual([]);
    expect(keylessProjection.provisionalSpeakerIds.size).toBe(0);
    expect(keylessProjection.speakerMap.size).toBe(0);
    expect(keylessProjection.speakerStatusMap.size).toBe(0);
    expect(voiceTagForSpeaker(null, [])).toBeNull();

    expect(paddedProjection.speakers).toEqual([]);
    expect(paddedProjection.speakerMap.get('ambiguous-local')).toBe(
      speakerIdentityGapLabel('unpromoted')
    );
    expect([...paddedProjection.speakerMap.values()]).not.toContain('provider-speaker-7');
  });
});

type ProjectionObservation = {
  meetingId: string;
  durableNames: string[];
  mappedNames: string[];
};

function SpeakerProjectionProbe({
  meetingId,
  observations,
}: {
  meetingId: string;
  observations: ProjectionObservation[];
}) {
  const projection = useSpeakers(meetingId);
  useLayoutEffect(() => {
    observations.push({
      meetingId,
      durableNames: projection.speakers.map((entry) => entry.name ?? ''),
      mappedNames: [...projection.speakerMap.values()],
    });
  }, [meetingId, observations, projection]);
  return createElement(
    'div',
    { 'data-meeting-id': meetingId },
    projection.speakers.map((entry) => entry.name).join('|')
  );
}

function fireSpeakerEvent(event: string, meetingId: string): void {
  for (const handler of speakerHandlers.get(event) ?? []) handler({ payload: meetingId });
}

async function flushSpeakerHarness(ms = 0): Promise<void> {
  await act(async () => {
    await new Promise<void>((resolve) => setTimeout(resolve, ms));
  });
}

describe('useSpeakers listener and meeting isolation', () => {
  let container: HTMLDivElement;
  let root: Root;
  let mounted: boolean;

  beforeEach(() => {
    speakerRequests.length = 0;
    speakerHandlers.clear();
    speakerListenAttempts.clear();
    speakerRejectRemaining.clear();
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
    mounted = true;
  });

  afterEach(async () => {
    if (mounted) {
      await act(async () => root.unmount());
    }
    container.remove();
  });

  it('never projects meeting A identity into meeting B and ignores late A/unmounted responses', async () => {
    const observations: ProjectionObservation[] = [];
    await act(async () => {
      root.render(createElement(SpeakerProjectionProbe, { meetingId: 'meeting-a', observations }));
    });
    await flushSpeakerHarness();
    expect(speakerRequests.map((request) => request.meetingId)).toEqual(['meeting-a']);

    await act(async () => {
      speakerRequests[0]?.resolve([
        {
          ...mk('cluster-a', {
            name: 'Alice from meeting A',
            match: 'voice_library',
            voiceProfileId: 'profile-a',
          }),
          meeting_id: 'meeting-a',
        },
      ]);
      await Promise.resolve();
    });
    expect(container.textContent).toContain('Alice from meeting A');

    await act(async () => fireSpeakerEvent('speaker-updated', 'meeting-a'));
    await flushSpeakerHarness(90);
    expect(speakerRequests.map((request) => request.meetingId)).toEqual(['meeting-a', 'meeting-a']);

    await act(async () => {
      root.render(createElement(SpeakerProjectionProbe, { meetingId: 'meeting-b', observations }));
    });
    await flushSpeakerHarness();

    expect(
      observations
        .filter((entry) => entry.meetingId === 'meeting-b')
        .some(
          (entry) =>
            entry.durableNames.includes('Alice from meeting A') ||
            entry.mappedNames.includes('Alice from meeting A')
        )
    ).toBe(false);
    expect(container.textContent).not.toContain('Alice from meeting A');
    expect(speakerRequests.at(-1)?.meetingId).toBe('meeting-b');

    await act(async () => {
      speakerRequests[1]?.resolve([
        {
          ...mk('late-a', { name: 'Late Alice', match: 'manual' }),
          meeting_id: 'meeting-a',
        },
      ]);
      await Promise.resolve();
    });
    expect(container.textContent).not.toContain('Late Alice');

    const meetingBRequest = speakerRequests.find((request) => request.meetingId === 'meeting-b');
    await act(async () => {
      meetingBRequest?.resolve([
        {
          ...mk('cluster-b', {
            name: 'Bob from meeting B',
            match: 'voice_library',
            voiceProfileId: 'profile-b',
          }),
          meeting_id: 'meeting-b',
        },
      ]);
      await Promise.resolve();
    });
    expect(container.textContent).toContain('Bob from meeting B');
    expect(container.textContent).not.toContain('Alice');

    await act(async () => fireSpeakerEvent('speaker-heal', 'meeting-b'));
    await flushSpeakerHarness(90);
    const lateBRequest = speakerRequests.at(-1);
    expect(lateBRequest?.meetingId).toBe('meeting-b');
    await act(async () => root.unmount());
    mounted = false;
    await act(async () => {
      lateBRequest?.resolve([
        {
          ...mk('late-b', { name: 'Late Bob', match: 'manual' }),
          meeting_id: 'meeting-b',
        },
      ]);
      await Promise.resolve();
    });
    expect(container.textContent).toBe('');
    expect([...speakerHandlers.values()].flat()).toHaveLength(0);
  });

  it('keeps the initial snapshot behind a reject-once listener retry with no registration gap', async () => {
    speakerRejectRemaining.set('speaker-heal', 1);
    const observations: ProjectionObservation[] = [];
    await act(async () => {
      root.render(
        createElement(SpeakerProjectionProbe, { meetingId: 'meeting-retry', observations })
      );
    });
    await flushSpeakerHarness();

    expect(speakerRequests).toHaveLength(0);
    expect(speakerListenAttempts.get('speaker-heal')).toBe(1);
    await flushSpeakerHarness(40);

    expect(speakerListenAttempts.get('speaker-updated')).toBe(2);
    expect(speakerListenAttempts.get('speaker-heal')).toBe(2);
    expect(speakerHandlers.get('speaker-updated')).toHaveLength(1);
    expect(speakerHandlers.get('speaker-heal')).toHaveLength(1);
    expect(speakerRequests.map((request) => request.meetingId)).toEqual(['meeting-retry']);
  });

  it('bounds permanent listener rejection and cancels every successful peer on unmount', async () => {
    speakerRejectRemaining.set('speaker-heal', 99);
    const observations: ProjectionObservation[] = [];
    await act(async () => {
      root.render(
        createElement(SpeakerProjectionProbe, { meetingId: 'meeting-permanent', observations })
      );
    });
    await flushSpeakerHarness(150);

    expect(speakerListenAttempts.get('speaker-updated')).toBe(3);
    expect(speakerListenAttempts.get('speaker-heal')).toBe(3);
    expect(speakerRequests).toHaveLength(0);
    expect(speakerHandlers.get('speaker-updated') ?? []).toHaveLength(0);

    await act(async () => root.unmount());
    mounted = false;
    const attemptsAtUnmount = speakerListenAttempts.get('speaker-heal');
    await flushSpeakerHarness(60);
    expect(speakerListenAttempts.get('speaker-heal')).toBe(attemptsAtUnmount);
    expect([...speakerHandlers.values()].flat()).toHaveLength(0);
  });
  it("publishes the order the numbers run over, and a view that folds it keeps a resting speaker's place", async () => {
    // LUM-0329, through the real hooks: the view computes its order from the speakers on
    // show, as all six live views do, and is numbered from what `useSpeakers` published.
    resetSpeakerNumberingSourceForTests();
    resetStickySpeakerNumberingForTests();
    const seen: Array<{ shown: string[]; order: string[] }> = [];
    function View() {
      const { speakers } = useSpeakers('meeting-n');
      const shown = useMemo(() => speakerNumberingOrder(speakers), [speakers]);
      const order = useStickySpeakerNumbering('meeting-n', shown);
      useLayoutEffect(() => {
        seen.push({ shown, order });
      }, [shown, order]);
      return null;
    }
    const rows = (second: string): Speaker[] =>
      [
        ['first', 'unknown', 10],
        ['second', second, 20],
        ['third', 'unknown', 30],
      ].map(([id, match, createdAt]) => ({
        ...mk(id as string, { match: match as string }),
        meeting_id: 'meeting-n',
        created_at: createdAt as number,
      }));
    let first = true;
    const next = async (second: string) => {
      // The mount asks once; after that a speaker event makes the hook ask again.
      if (!first) {
        const asked = speakerRequests.length;
        await act(async () => fireSpeakerEvent('speaker-updated', 'meeting-n'));
        await flushSpeakerHarness(90);
        expect(speakerRequests.length).toBe(asked + 1);
      }
      first = false;
      await act(async () => speakerRequests[speakerRequests.length - 1]?.resolve(rows(second)));
      await flushSpeakerHarness();
      return seen[seen.length - 1];
    };

    await act(async () => {
      root.render(createElement(View));
    });
    await flushSpeakerHarness();

    const all = ['first', 'second', 'third'];
    expect(await next('unknown')).toEqual({ shown: all, order: all });
    expect(publishedSpeakerNumberingOrder('meeting-n')).toEqual(all);

    // The second speaker rests: off the list, and the third is still third.
    expect(await next('resting')).toEqual({ shown: ['first', 'third'], order: all });
    expect(publishedSpeakerNumberingOrder('meeting-n')).toEqual(all);

    // It speaks again: back in its own place.
    expect(await next('unknown')).toEqual({ shown: all, order: all });

    // Hidden for good, as at Stop: the gap closes.
    expect(await next('provisional')).toEqual({
      shown: ['first', 'third'],
      order: ['first', 'third'],
    });
  });

  it('a second reader of the same meeting, mounting later, does not blank the published order', async () => {
    resetSpeakerNumberingSourceForTests();
    resetStickySpeakerNumberingForTests();
    const seen: Array<{ tick: number; order: string[] }> = [];
    function View({ tick }: { tick: number }) {
      const { speakers } = useSpeakers('meeting-n');
      const shown = useMemo(() => speakerNumberingOrder(speakers), [speakers]);
      const order = useStickySpeakerNumbering('meeting-n', shown);
      useLayoutEffect(() => {
        seen.push({ tick, order });
      }, [tick, order]);
      return null;
    }
    function LateReader() {
      useSpeakers('meeting-n');
      return null;
    }
    function Page({ late, tick }: { late: boolean; tick: number }) {
      return createElement(
        'div',
        null,
        late ? createElement(LateReader) : null,
        createElement(View, { tick })
      );
    }
    const all = ['first', 'second', 'third'];
    const rows: Speaker[] = all.map((id, index) => ({
      ...mk(id),
      meeting_id: 'meeting-n',
      created_at: (index + 1) * 10,
    }));

    await act(async () => {
      root.render(createElement(Page, { late: false, tick: 0 }));
    });
    await flushSpeakerHarness();
    await act(async () => speakerRequests[speakerRequests.length - 1]?.resolve(rows));
    await flushSpeakerHarness();
    expect(seen[seen.length - 1]).toEqual({ tick: 0, order: all });

    // As when a recording finishes on the session page: the header's avatars mount with a
    // `useSpeakers` of their own in the render in which the loaded transcript renders again.
    await act(async () => {
      root.render(createElement(Page, { late: true, tick: 1 }));
    });
    await flushSpeakerHarness();
    expect(speakerRequests.length).toBe(2); // the late reader has asked and not been answered
    expect(publishedSpeakerNumberingOrder('meeting-n')).toEqual(all);
    expect(seen[seen.length - 1]).toEqual({ tick: 1, order: all });
  });

  it('under StrictMode a late reader counted in, out and in again keeps the published order', async () => {
    resetSpeakerNumberingSourceForTests();
    resetStickySpeakerNumberingForTests();
    function Reader() {
      useSpeakers('meeting-n');
      return null;
    }
    function Page({ late }: { late: boolean }) {
      return createElement(
        StrictMode,
        null,
        createElement(Reader, { key: 'first' }),
        late ? createElement(Reader, { key: 'late' }) : null
      );
    }
    const all = ['first', 'second', 'third'];
    const rows: Speaker[] = all.map((id, index) => ({
      ...mk(id),
      meeting_id: 'meeting-n',
      created_at: (index + 1) * 10,
    }));

    await act(async () => {
      root.render(createElement(Page, { late: false }));
    });
    await flushSpeakerHarness();
    await act(async () => speakerRequests[speakerRequests.length - 1]?.resolve(rows));
    await flushSpeakerHarness();
    expect(publishedSpeakerNumberingOrder('meeting-n')).toEqual(all);

    // The late reader's mount effects run, are undone, and run again.
    await act(async () => {
      root.render(createElement(Page, { late: true }));
    });
    await flushSpeakerHarness();
    expect(publishedSpeakerNumberingOrder('meeting-n')).toEqual(all);

    await act(async () => {
      root.render(createElement(Page, { late: false }));
    });
    await flushSpeakerHarness();
    expect(publishedSpeakerNumberingOrder('meeting-n')).toEqual(all);

    await act(async () => root.unmount());
    mounted = false;
    expect(publishedSpeakerNumberingOrder('meeting-n')).toBeUndefined();
  });

  it('a reader moved to another meeting and back keeps and forgets the right orders', async () => {
    resetSpeakerNumberingSourceForTests();
    resetStickySpeakerNumberingForTests();
    function Reader({ meetingId }: { meetingId: string }) {
      useSpeakers(meetingId);
      return null;
    }
    const all = ['first', 'second'];
    const rows: Speaker[] = all.map((id, index) => ({
      ...mk(id),
      meeting_id: 'meeting-a',
      created_at: (index + 1) * 10,
    }));

    await act(async () => {
      root.render(createElement(Reader, { meetingId: 'meeting-a' }));
    });
    await flushSpeakerHarness();
    await act(async () => speakerRequests[speakerRequests.length - 1]?.resolve(rows));
    await flushSpeakerHarness();
    expect(publishedSpeakerNumberingOrder('meeting-a')).toEqual(all);

    // To meeting B, whose list never arrives: A has no reader left, B has nothing loaded.
    await act(async () => {
      root.render(createElement(Reader, { meetingId: 'meeting-b' }));
    });
    await flushSpeakerHarness();
    expect(publishedSpeakerNumberingOrder('meeting-a')).toBeUndefined();
    expect(publishedSpeakerNumberingOrder('meeting-b')).toBeUndefined();

    // Back to A before B loaded. The hook still holds A's list, so it publishes in the
    // render, before the effects count it out as B's reader and in as A's.
    await act(async () => {
      root.render(createElement(Reader, { meetingId: 'meeting-a' }));
    });
    await flushSpeakerHarness();
    expect(publishedSpeakerNumberingOrder('meeting-a')).toEqual(all);
    expect(publishedSpeakerNumberingOrder('meeting-b')).toBeUndefined();

    await act(async () => root.unmount());
    mounted = false;
    expect(publishedSpeakerNumberingOrder('meeting-a')).toBeUndefined();
  });
});
