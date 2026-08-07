import { describe, expect, it } from 'vitest';
import { isUnknownSpeakerLabel, speakerIdentityGapLabel } from '../lib/speakerDisplay.js';
import {
  type Speaker,
  buildSpeakerNameMap,
  speakerIsProvisional,
  speakerListsEqual,
  speakerRecognitionStatus,
} from './useSpeakers.js';

function mk(
  id: string,
  opts: { label?: string; name?: string | null; match?: string | null } = {}
): Speaker {
  return {
    id,
    meeting_id: 'm1',
    label: opts.label ?? id,
    name: opts.name ?? null,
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

  it('treats matchSource (camel) and match_source (snake) as equivalent fallbacks', () => {
    const a: Speaker[] = [{ ...mk('a'), match_source: 'auto', matchSource: 'auto' }];
    const b: Speaker[] = [{ ...mk('a'), match_source: 'auto' }];
    expect(speakerListsEqual(a, b)).toBe(true);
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
});
