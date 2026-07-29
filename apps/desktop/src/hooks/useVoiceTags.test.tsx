// @vitest-environment happy-dom
/**
 * The hook side of the LUM-0134 voice tag: the letter a speaker gets must be
 * stable for the whole meeting, must not bleed into the next meeting, and the
 * resolver identity must stay referentially stable so threading it through the
 * memoised caption/tail components cannot repaint the transcript prefix on
 * every final.
 *
 * The remount and cross-surface blocks below lock the two follow-up defects
 * found by the adversarial review of the shipped feature (F1/F2): tag order
 * used to live in a per-component `useRef`, so a remount recomputed
 * first-appearance from a possibly auto-healed transcript, and the two live
 * surfaces each kept their own alphabet over different sentence lists.
 */
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { Sentence } from '../lib/transcript.js';
import { mergeVoiceTagOrder } from '../lib/voiceTag.js';
import {
  resetVoiceTagOrderForTests,
  useVoiceTagResolver,
  voiceTagBudgetForSurface,
} from './useVoiceTags.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type Resolver = (speakerId: string | null) => string | null;

function sentence(id: string, speakerId: string | null): Sentence {
  return {
    id,
    speakerId,
    startMs: 0,
    endMs: 1_000,
    text: 'hello',
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: true,
  };
}

let container: HTMLDivElement;
let root: Root;
let resolve: Resolver = () => null;
const resolverIdentities: Resolver[] = [];

function Probe({
  meetingId,
  sentences,
}: {
  meetingId: string | null;
  sentences: Sentence[];
}) {
  resolve = useVoiceTagResolver(meetingId, sentences);
  resolverIdentities.push(resolve);
  return null;
}

/** Second live surface — captures its own resolver instead of the shared one. */
function CaptureProbe({
  meetingId,
  sentences,
  onResolve,
}: {
  meetingId: string | null;
  sentences: Sentence[];
  onResolve: (resolver: Resolver) => void;
}) {
  onResolve(useVoiceTagResolver(meetingId, sentences));
  return null;
}

function BoundedProbe({
  meetingId,
  sentences,
  eligibleSpeakerIds,
  maxTags,
}: {
  meetingId: string | null;
  sentences: Sentence[];
  eligibleSpeakerIds: ReadonlySet<string>;
  maxTags: number;
}) {
  resolve = useVoiceTagResolver(meetingId, sentences, eligibleSpeakerIds, maxTags);
  return null;
}

function render(meetingId: string | null, sentences: Sentence[]) {
  act(() => {
    root.render(<Probe meetingId={meetingId} sentences={sentences} />);
  });
}

function renderBounded(
  meetingId: string | null,
  sentences: Sentence[],
  eligibleSpeakerIds: ReadonlySet<string>,
  maxTags: number
) {
  act(() => {
    root.render(
      <BoundedProbe
        meetingId={meetingId}
        sentences={sentences}
        eligibleSpeakerIds={eligibleSpeakerIds}
        maxTags={maxTags}
      />
    );
  });
}

/** Drop the mounted tree and start a fresh one — models Pulse's Captions toggle. */
function remount() {
  act(() => root.unmount());
  container = document.createElement('div');
  root = createRoot(container);
}

describe('useVoiceTagResolver', () => {
  beforeEach(() => {
    resetVoiceTagOrderForTests();
    container = document.createElement('div');
    root = createRoot(container);
    resolverIdentities.length = 0;
  });
  afterEach(() => {
    act(() => root.unmount());
  });

  it('tags speakers by transcript first appearance', () => {
    render('m1', [sentence('s1', 'a'), sentence('s2', 'b'), sentence('s3', 'a')]);
    expect(resolve('a')).toBe('A');
    expect(resolve('b')).toBe('B');
    expect(resolve(null)).toBeNull();
  });

  it('keeps a speaker on the same letter when an earlier row is re-attributed', () => {
    // Auto-heal can rewrite the FIRST row's speaker mid-meeting. Recomputing
    // first-appearance from scratch would then swap two people's letters.
    render('m1', [sentence('s1', 'a'), sentence('s2', 'b')]);
    expect(resolve('a')).toBe('A');
    expect(resolve('b')).toBe('B');
    render('m1', [sentence('s1', 'b'), sentence('s2', 'b')]);
    expect(resolve('a')).toBe('A');
    expect(resolve('b')).toBe('B');
  });

  it('starts a fresh alphabet for a different meeting', () => {
    render('m1', [sentence('s1', 'a'), sentence('s2', 'b')]);
    expect(resolve('b')).toBe('B');
    render('m2', [sentence('t1', 'x')]);
    expect(resolve('x')).toBe('A');
  });

  it('returns a referentially stable resolver across finals updates', () => {
    render('m1', [sentence('s1', 'a')]);
    render('m1', [sentence('s1', 'a'), sentence('s2', 'b')]);
    render('m1', [sentence('s1', 'a'), sentence('s2', 'b'), sentence('s3', 'c')]);
    expect(resolverIdentities.length).toBeGreaterThan(1);
    for (const fn of resolverIdentities) expect(fn).toBe(resolverIdentities[0]);
    // …and it still reads through to the newest order.
    expect(resolve('c')).toBe('C');
  });
});

describe('useVoiceTagResolver remount stability (F1)', () => {
  beforeEach(() => {
    resetVoiceTagOrderForTests();
    container = document.createElement('div');
    root = createRoot(container);
  });
  afterEach(() => {
    act(() => root.unmount());
  });

  it('keeps letters across an unmount + remount after an auto-heal', () => {
    // Pulse renders the caption core conditionally on `showTranscript`, so a
    // Captions collapse/expand unmounts it. With per-component state the fresh
    // mount recomputed first-appearance from the HEALED transcript, where `b`
    // now owns the first row — handing `b` the letter `a` was already wearing.
    render('m1', [sentence('s1', 'a'), sentence('s2', 'b')]);
    expect(resolve('a')).toBe('A');
    expect(resolve('b')).toBe('B');

    render('m1', [sentence('s1', 'b'), sentence('s2', 'b')]);
    remount();
    render('m1', [sentence('s1', 'b'), sentence('s2', 'b')]);

    expect(resolve('a')).toBe('A');
    expect(resolve('b')).toBe('B');
  });

  it('still resets the alphabet when the meeting changes across a remount', () => {
    render('m1', [sentence('s1', 'a'), sentence('s2', 'b')]);
    expect(resolve('b')).toBe('B');
    remount();
    render('m2', [sentence('t1', 'x'), sentence('t2', 'y')]);
    // No bleed: m1's ids must not have reserved slots in m2's alphabet.
    expect(resolve('x')).toBe('A');
    expect(resolve('y')).toBe('B');
    expect(resolve('a')).toBe('C');
  });
});

describe('useVoiceTagResolver authoritative admission (LUM-0103)', () => {
  beforeEach(() => {
    resetVoiceTagOrderForTests();
    container = document.createElement('div');
    root = createRoot(container);
  });
  afterEach(() => {
    act(() => root.unmount());
  });

  it('does not turn every rejected acoustic cluster into a user-visible identity', () => {
    renderBounded(
      'm1',
      [sentence('s1', 'a'), sentence('s2', 'rejected'), sentence('s3', 'b')],
      new Set(['a', 'b']),
      2
    );
    expect(resolve('a')).toBe('A');
    expect(resolve('b')).toBe('B');
    expect(resolve('rejected')).toBe('?');
  });

  it('allows an initially unresolved id to gain a stable tag after backend admission', () => {
    const finals = [sentence('s1', 'a')];
    renderBounded('m1', finals, new Set(), 2);
    expect(resolve('a')).toBe('?');

    renderBounded('m1', finals, new Set(['a']), 2);
    expect(resolve('a')).toBe('A');
  });

  it('does not recycle or overspend tags when the evidence-ranked projection rotates', () => {
    const finals = [
      sentence('s1', 'a'),
      sentence('s2', 'b'),
      sentence('s3', 'c'),
      sentence('s4', 'd'),
    ];
    renderBounded('m1', finals, new Set(['a', 'b']), 2);
    expect(resolve('a')).toBe('A');
    expect(resolve('b')).toBe('B');

    renderBounded('m1', finals, new Set(['c', 'd']), 2);
    expect(resolve('a')).toBe('A');
    expect(resolve('b')).toBe('B');
    expect(resolve('c')).toBe('?');
    expect(resolve('d')).toBe('?');
  });
});

describe('useVoiceTagResolver cross-surface agreement (F2)', () => {
  // The reported repro: Pulse's caption core folds the RAW grouped finals
  // ([named, prov, later]) while the main window folded the already
  // `coalesceTrailingProvisionalTurn`-ed list ([named, later]), so the same
  // person rendered as `C` in Pulse and `B` in the main window.
  const rawFinals = [sentence('n1', 'named'), sentence('n2', 'prov'), sentence('n3', 'later')];
  const coalescedFinals = [sentence('n1', 'named'), sentence('n3', 'later')];

  let pulse: Resolver = () => null;
  let mainWindow: Resolver = () => null;

  beforeEach(() => {
    resetVoiceTagOrderForTests();
    container = document.createElement('div');
    root = createRoot(container);
    pulse = () => null;
    mainWindow = () => null;
  });
  afterEach(() => {
    act(() => root.unmount());
  });

  function renderBoth(first: Sentence[], second: Sentence[]) {
    act(() => {
      root.render(
        <>
          <CaptureProbe
            meetingId="m1"
            sentences={first}
            onResolve={(r) => {
              pulse = r;
            }}
          />
          <CaptureProbe
            meetingId="m1"
            sentences={second}
            onResolve={(r) => {
              mainWindow = r;
            }}
          />
        </>
      );
    });
  }

  it('gives one shared alphabet to two surfaces mounted over different lists', () => {
    renderBoth(rawFinals, coalescedFinals);
    expect(mainWindow('later')).toBe(pulse('later'));
    // Pulse folded first, so `prov` owns B and `later` owns C on both surfaces.
    expect(pulse('later')).toBe('C');
  });

  it('agrees regardless of which surface mounted first', () => {
    renderBoth(coalescedFinals, rawFinals);
    // `pulse` is now the first child (coalesced list) — names kept for symmetry.
    expect(mainWindow('later')).toBe(pulse('later'));
    expect(mainWindow('named')).toBe(pulse('named'));
    expect(pulse('named')).not.toBe(pulse('later'));
  });

  it('reaches the same alphabet in an independent window realm from the same finals', () => {
    // Pulse is a separate Tauri webview, so it holds its OWN copy of the
    // module-level order — resetting between the two mounts models that realm
    // boundary. The windows agree because they fold the SAME list, not because
    // they share the variable.
    render('m1', rawFinals);
    const inPulse = resolve('later');

    resetVoiceTagOrderForTests();
    remount();
    render('m1', rawFinals);

    expect(resolve('later')).toBe(inPulse);
    expect(inPulse).toBe('C');
  });

  it('documents the hazard: a coalesced list spends one letter fewer', () => {
    // This is exactly why the module-level state alone could NOT fix F2, and
    // why both live surfaces must feed the resolver raw grouped finals.
    resetVoiceTagOrderForTests();
    render('m1', coalescedFinals);
    expect(resolve('later')).toBe('B');
  });
});

describe('live surfaces feed the resolver raw grouped finals (F2 source lock)', () => {
  const here = dirname(fileURLToPath(import.meta.url));
  const surfaces = ['LiveTranscript.tsx', 'LiveTranscriptCaptionCore.tsx'];

  for (const file of surfaces) {
    it(`${file} does not pass a coalesced sentence list`, () => {
      const source = readFileSync(join(here, '../components', file), 'utf8');
      const call = source.match(/useVoiceTagResolver\(\s*meetingId,\s*([A-Za-z0-9_]+)\s*(?:,|\))/);
      expect(call, `${file} must call useVoiceTagResolver(meetingId, <grouped finals>)`).not.toBe(
        null
      );
      const identifier = call?.[1] ?? '';

      const declarationStart = source.indexOf(`const ${identifier} =`);
      expect(
        declarationStart,
        `${file}: cannot find where ${identifier} is declared`
      ).toBeGreaterThan(-1);
      const nextDeclaration = source.indexOf('\n  const ', declarationStart + 1);
      const declaration = source.slice(
        declarationStart,
        nextDeclaration > declarationStart ? nextDeclaration : source.length
      );

      const why =
        'A coalesced list hides short unresolved runs, so the other live surface spends a different number of letters and the same person gets two letters at once.';
      expect(
        declaration.includes('coalesce'),
        `${file}: voice tag order is built from ${identifier}, which is a coalesced view. ${why}`
      ).toBe(false);
    });

    it(`${file} gates raw ids through the authoritative projection and configured budget`, () => {
      const source = readFileSync(join(here, '../components', file), 'utf8');
      expect(source).toMatch(
        /useVoiceTagResolver\(\s*meetingId,\s*[A-Za-z0-9_]+,\s*voiceTagEligibleSpeakerIds,\s*voiceTagBudget\s*\)/
      );
    });
  }
});

const moduleDir = dirname(fileURLToPath(import.meta.url));

describe('voiceTagBudgetForSurface (LUM-0154)', () => {
  it('bounds the alphabet during live capture', () => {
    expect(voiceTagBudgetForSurface({ isLiveCapture: true, configuredMaxSpeakers: 20 })).toBe(20);
    expect(voiceTagBudgetForSurface({ isLiveCapture: true, configuredMaxSpeakers: null })).toBe(0);
    expect(
      voiceTagBudgetForSurface({ isLiveCapture: true, configuredMaxSpeakers: undefined })
    ).toBe(0);
  });

  it('removes the bound once the meeting is over', () => {
    // The persisted set is terminal — nothing can flicker — and the owner's
    // meetings already sit AT the cap (20 speaker rows vs a budget of 20),
    // which starved the marker to '?' on exactly the unpromoted rows.
    expect(voiceTagBudgetForSurface({ isLiveCapture: false, configuredMaxSpeakers: 20 })).toBe(
      Number.POSITIVE_INFINITY
    );
  });

  it('a finished meeting at the live cap still resolves distinct letters', () => {
    const ids = Array.from({ length: 24 }, (_, i) => `spk-${i}`);
    const live = mergeVoiceTagOrder(
      [],
      ids,
      new Set(ids),
      voiceTagBudgetForSurface({ isLiveCapture: true, configuredMaxSpeakers: 20 })
    );
    const done = mergeVoiceTagOrder(
      [],
      ids,
      new Set(ids),
      voiceTagBudgetForSurface({ isLiveCapture: false, configuredMaxSpeakers: 20 })
    );
    expect(live).toHaveLength(20);
    expect(done).toHaveLength(24);
  });
});

describe('LUM-0154: the saved transcript row path carries the voice tag', () => {
  it('passes `voiceTag` on the playback/post-meeting rowProps, not only live captions', () => {
    const source = readFileSync(join(moduleDir, '../components/LiveTranscript.tsx'), 'utf8');
    // Regression guard for the shipped defect: `rowProps` used to omit
    // `voiceTag` entirely, so every "Unknown speaker" line lost its only
    // differentiator the moment the meeting ended.
    expect(source).toMatch(
      /const rowProps = \{[\s\S]*?voiceTag: transcriptVoiceTag\(s\.speakerId\)/
    );
  });
});
