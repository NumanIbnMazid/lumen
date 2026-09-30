// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { type Sentence, markSpeakerContinuations, speakerColor } from '../lib/transcript.js';
import { projectTranscriptParagraphs } from '../lib/transcriptParagraphs.js';
import { TranscriptParagraph } from './TranscriptParagraph.js';
import type { TranscriptSpeakerCorrectionUi } from './TranscriptSpeakerAssignMenu.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/**
 * Computed accessible name via content, not an attribute — same pattern as
 * `TranscriptSentenceRow.a11yName.test.tsx`'s `accessibleText`. An `aria-label`
 * on the header itself would be prohibited on its implicit `generic` role
 * (independent review, LUM-0192 round 2), so a continuation header's name
 * must be provable from what a real accessible-name computation would read:
 * text content, skipping anything `aria-hidden`.
 */
function accessibleText(node: Node): string {
  if (node instanceof Element && node.getAttribute('aria-hidden') === 'true') return '';
  if (node.nodeType === Node.TEXT_NODE) return node.textContent ?? '';
  return Array.from(node.childNodes, accessibleText).join('');
}

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
});

function sentence(id: string, speakerId: string | null, text: string, startMs: number): Sentence {
  return {
    id,
    speakerId,
    startMs,
    endMs: startMs + 2_000,
    text,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: true,
  };
}

function renderRows(
  rows: Sentence[],
  identities: ReadonlyMap<string, string>,
  names: ReadonlyMap<string, string>,
  speakerCorrection?: TranscriptSpeakerCorrectionUi,
  lineControls?: {
    onSeek: (sentence: Sentence) => void;
    onExportClip: (sentence: Sentence) => void;
  },
  isEstimatedTime = false
) {
  const paragraphs = projectTranscriptParagraphs(rows, identities);
  const order = Array.from(new Set(rows.flatMap((row) => (row.speakerId ? [row.speakerId] : []))));
  act(() => {
    root.render(
      paragraphs.map((paragraph) => (
        <TranscriptParagraph
          key={paragraph.key}
          paragraph={paragraph}
          getLineProps={({ sentence: row }) => ({
            sentence: row,
            speakerName: row.speakerId
              ? (names.get(row.speakerId) ?? 'Unknown speaker')
              : 'Unknown speaker',
            color: speakerColor(row.speakerId, order),
            order,
            displayMs: row.startMs,
            isEstimatedTime,
            formatTime: (ms) => `00:${String(ms / 1_000).padStart(2, '0')}`,
            isLatest: false,
            isSpeakingNow: false,
            ...(speakerCorrection ? { speakerCorrection } : {}),
            ...(lineControls
              ? {
                  onSeek: () => lineControls.onSeek(row),
                  onExportClip: lineControls.onExportClip,
                }
              : {}),
          })}
        />
      ))
    );
  });
}

describe('same-speaker transcript paragraph', () => {
  it('renders seven adjacent canonical-owner turns as one accessible semantic paragraph', () => {
    const rows = Array.from({ length: 7 }, (_, index) =>
      sentence(
        `turn-${String(index + 1).padStart(32, '0')}`,
        index % 2 === 0 ? 'cluster-a' : 'cluster-b',
        `Stable line ${index + 1}.`,
        2_000 + index * 3_000
      )
    );
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);
    const names = new Map([
      ['cluster-a', 'Known person'],
      ['cluster-b', 'Known person'],
    ]);
    const onSeek = vi.fn();
    const onExportClip = vi.fn();

    renderRows(
      rows,
      identities,
      names,
      {
        openSentenceId: null,
        onOpen: vi.fn(),
      },
      { onSeek, onExportClip }
    );

    expect(container.querySelectorAll('article')).toHaveLength(1);
    expect(container.querySelectorAll('.lumen-transcript-semantic-paragraph')).toHaveLength(1);
    expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
    expect(container.querySelectorAll('.lumen-transcript-turn-colon')).toHaveLength(1);
    expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(7);
    const correctionTargets = Array.from(
      container.querySelectorAll<HTMLButtonElement>('button[aria-label*="Change speaker"]')
    );
    expect(correctionTargets).toHaveLength(7);
    expect(new Set(correctionTargets.map((target) => target.getAttribute('aria-label'))).size).toBe(
      7
    );
    const clipTargets = Array.from(
      container.querySelectorAll<HTMLButtonElement>('.lumen-transcript-paragraph-clip-action')
    );
    const timeTargets = Array.from(
      container.querySelectorAll<HTMLButtonElement>('.lumen-transcript-time--clickable')
    );
    expect(timeTargets).toHaveLength(7);
    expect(clipTargets).toHaveLength(7);
    expect(new Set(clipTargets.map((target) => target.getAttribute('aria-label'))).size).toBe(7);
    const lineFragments = Array.from(
      container.querySelectorAll<HTMLElement>('[data-transcript-line-key]')
    );
    for (const [index, fragment] of lineFragments.entries()) {
      const controls = Array.from(fragment.querySelectorAll<HTMLButtonElement>('button'));
      expect(controls).toHaveLength(3);
      expect(controls[0]?.classList.contains('lumen-transcript-time--clickable')).toBe(true);
      expect(controls[0]?.textContent).toBe(`00:${String(2 + index * 3).padStart(2, '0')}`);
      expect(controls[1]?.getAttribute('aria-label')).toBe(
        `Export audio clip for transcript line ${index + 1}`
      );
      expect(controls[2]?.dataset.transcriptLineCorrection).toBe(
        `turn-${String(index + 1).padStart(32, '0')}`
      );
      expect(
        controls.every((control) => !control.disabled && control.getAttribute('tabindex') !== '-1')
      ).toBe(true);
    }
    act(() => timeTargets[0]?.click());
    act(() => clipTargets[0]?.click());
    expect(onSeek).toHaveBeenCalledWith(rows[0]);
    expect(onExportClip).toHaveBeenCalledWith(rows[0]);
    expect(container.textContent?.match(/Known person/g)).toHaveLength(1);
    for (let index = 1; index <= 7; index += 1) {
      expect(container.textContent).toContain(`Stable line ${index}.`);
    }
  });

  it('reopens the header after an honestly unattributed interruption', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'Before interruption.', 2_000),
      sentence('turn-unknown', null, 'Brief unattributed interruption.', 5_000),
      sentence('turn-b', 'cluster-b', 'Known person returns.', 7_000),
    ];
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);
    const names = new Map([
      ['cluster-a', 'Known person'],
      ['cluster-b', 'Known person'],
    ]);

    renderRows(rows, identities, names);

    const headers = Array.from(
      container.querySelectorAll('.lumen-transcript-speaker-name'),
      (element) => element.textContent
    );
    expect(headers).toEqual(['Known person', 'Unknown speaker', 'Known person']);
    expect(container.querySelectorAll('article')).toHaveLength(3);
    expect(container.querySelectorAll('.lumen-transcript-semantic-paragraph')).toHaveLength(3);
  });

  it('keeps different profiles separate when their display names happen to match', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'First Alex.', 2_000),
      sentence('turn-b', 'cluster-b', 'Second Alex.', 5_000),
    ];
    const identities = new Map([
      ['cluster-a', 'profile:person-a'],
      ['cluster-b', 'profile:person-b'],
    ]);
    const names = new Map([
      ['cluster-a', 'Alex'],
      ['cluster-b', 'Alex'],
    ]);

    renderRows(rows, identities, names);

    expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(2);
    expect(container.querySelectorAll('article')).toHaveLength(2);
  });

  it('groups the actions of each line for hover and focus, and leaves the text uncoloured (LUM-0302)', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'Opening line.', 2_000),
      sentence('turn-b', 'cluster-a', 'A second line.', 5_000),
    ];
    const identities = new Map([['cluster-a', 'profile:known-person']]);
    const names = new Map([['cluster-a', 'Known person']]);

    renderRows(
      rows,
      identities,
      names,
      { openSentenceId: null, onOpen: vi.fn() },
      { onSeek: vi.fn(), onExportClip: vi.fn() }
    );

    for (const key of ['turn-a', 'turn-b']) {
      const line = container.querySelector<HTMLElement>(`[data-transcript-line-key="${key}"]`);
      const actions = line?.querySelector('.lumen-transcript-line-actions');
      // The clip and the speaker correction travel together; the time stays outside, visible.
      expect(actions?.querySelector('[aria-label^="Export audio clip"]')).not.toBeNull();
      expect(
        actions?.querySelector('.lumen-transcript-continuation-speaker-action')
      ).not.toBeNull();
      expect(actions?.querySelector('.lumen-transcript-time')).toBeNull();
      expect(line?.querySelector('.lumen-transcript-time')).not.toBeNull();
      // The speaker colour marks the label, not every word the speaker said.
      expect(line?.style.color).toBe('');
    }
    const label = container.querySelector<HTMLElement>('.lumen-transcript-speaker-name');
    expect(label?.style.color).toContain('--lumen-speaker-label-');
  });

  it('renders no toolbar on a line with nothing to act on (LUM-0302)', () => {
    // Pulse, the overlay, Home captions and the Audio tab pass no line actions;
    // an empty toolbar kept an 88px margin and drew a stray ring on hover.
    renderRows([sentence('turn-a', 'cluster-a', 'Opening line.', 2_000)], new Map(), new Map());
    expect(container.querySelector('[data-transcript-line-key="turn-a"]')).not.toBeNull();
    expect(container.querySelector('.lumen-transcript-line-actions')).toBeNull();
  });

  function renderEditable(row: Sentence, extra: { isLiveTail?: boolean } = {}) {
    const paragraphs = projectTranscriptParagraphs([row], new Map());
    act(() => {
      root.render(
        paragraphs.map((paragraph) => (
          <TranscriptParagraph
            key={paragraph.key}
            paragraph={paragraph}
            getLineProps={({ sentence: line }) => ({
              sentence: line,
              speakerName: 'Known person',
              color: speakerColor(line.speakerId, ['cluster-a']),
              order: ['cluster-a'],
              displayMs: line.startMs,
              formatTime: (ms) => String(ms),
              isLatest: false,
              isSpeakingNow: false,
              onExportClip: vi.fn(),
              onEditText: vi.fn(),
              ...extra,
            })}
          />
        ))
      );
    });
  }

  it('hides the toolbar while a line is being edited, so it never covers the text box (LUM-0302)', () => {
    renderEditable(sentence('turn-a', 'cluster-a', 'Opening line.', 2_000));
    const edit = container.querySelector<HTMLButtonElement>(
      '[aria-label^="Edit text for transcript line"]'
    );
    expect(edit?.closest('.lumen-transcript-line-actions')).not.toBeNull();
    act(() => edit?.click());
    expect(container.querySelector('textarea')).not.toBeNull();
    expect(container.querySelector('.lumen-transcript-line-actions')).toBeNull();
    const cancel = Array.from(container.querySelectorAll('button')).find(
      (button) => button.textContent === 'Cancel'
    );
    act(() => cancel?.click());
    expect(container.querySelector('.lumen-transcript-line-actions')).not.toBeNull();
  });

  it('puts the Live pill after the words, not in the time column (LUM-0302)', () => {
    // In the time column it widened only the live line's column, so its words
    // jumped 23px left when the line finished.
    renderEditable(sentence('turn-a', 'cluster-a', 'Still speaking', 2_000), { isLiveTail: true });
    const pill = container.querySelector('.lumen-pill-live');
    expect(pill).not.toBeNull();
    expect(pill?.closest('.lumen-transcript-paragraph-line-meta')).toBeNull();
    expect(pill?.closest('.lumen-transcript-paragraph-line-body')).not.toBeNull();
  });

  it('keeps each continuation line correctable and exposes its own heal status', () => {
    const healed = sentence('turn-b', 'cluster-b', 'A healed continuation.', 5_000);
    healed.speakerUpdatedAt = 6_000;
    healed.speakerUpdateReason = 'local_first_relabel';
    const rows = [sentence('turn-a', 'cluster-a', 'Opening line.', 2_000), healed];
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);
    const names = new Map([
      ['cluster-a', 'Known person'],
      ['cluster-b', 'Known person'],
    ]);
    const onOpen = vi.fn();

    renderRows(rows, identities, names, { openSentenceId: null, onOpen });

    const continuation = container.querySelector('[data-transcript-line-key="turn-b"]');
    const correction = continuation?.querySelector<HTMLButtonElement>(
      '.lumen-transcript-continuation-speaker-action'
    );
    expect(correction?.getAttribute('aria-label')).toBe(
      'Known person. Change speaker for transcript line 2 at 00:05'
    );
    // Shown with the line's other actions on hover or keyboard focus (LUM-0302); an inline
    // opacity would pin it on every line again.
    expect(correction?.closest('.lumen-transcript-line-actions')).not.toBeNull();
    expect(correction?.style.opacity).toBe('');
    act(() => correction?.click());
    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(onOpen.mock.calls[0]?.[0]).toMatchObject({ id: 'turn-b', startMs: 5_000 });

    const corrected = continuation?.querySelector('.lumen-transcript-corrected-slot');
    expect(corrected?.getAttribute('data-visible')).toBe('true');
    expect(corrected?.getAttribute('aria-label')).toBe(
      'Speaker auto-corrected for transcript line 2'
    );
    expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
  });
});

describe('paragraph continuation renders the reader-visible header-reprint fix (LUM-0192)', () => {
  /**
   * The exact bounded-bridge shape `speakerContinuation.test.ts` proves at the
   * flag level ("the same cluster resuming after a short, adjacent
   * unattributed row is not re-headed") — a 200ms leading gap, a 200ms
   * unattributed run, a 200ms trailing gap, all well inside the backend's own
   * `BRIDGE_ADJACENCY_GAP_MS` (750ms) / `BRIDGE_MAX_UNATTRIBUTED_RUN_MS`
   * (1,200ms) envelope. Run through `markSpeakerContinuations` here, the real
   * function, so this proves the paragraph lane's wiring end to end rather
   * than a hand-set flag.
   */
  const bridgingRows: Sentence[] = [
    {
      id: 'turn-a',
      speakerId: 'cluster-a',
      startMs: 0,
      endMs: 2_000,
      text: 'Before the interruption.',
      speakerUpdatedAt: null,
      speakerUpdateReason: null,
      isComplete: true,
    },
    {
      id: 'turn-unknown',
      speakerId: null,
      startMs: 2_200,
      endMs: 2_400,
      text: 'Brief unattributed interruption.',
      speakerUpdatedAt: null,
      speakerUpdateReason: null,
      isComplete: true,
    },
    {
      id: 'turn-c',
      speakerId: 'cluster-a',
      startMs: 2_600,
      endMs: 4_000,
      text: 'Known person resumes.',
      speakerUpdatedAt: null,
      speakerUpdateReason: null,
      isComplete: true,
    },
  ];
  const identities = new Map([['cluster-a', 'profile:known-person']]);
  const names = new Map([['cluster-a', 'Known person']]);

  it('suppresses the repeated name and avatar, keeps a time, and keeps the block non-emptily named for a screen reader', () => {
    renderRows(markSpeakerContinuations(bridgingRows, identities), identities, names, {
      openSentenceId: null,
      openBlockSentenceId: null,
      onOpen: vi.fn(),
      onOpenBlock: vi.fn(),
    });

    const articles = container.querySelectorAll('article');
    expect(articles).toHaveLength(3);

    // The first block is an ordinary header — nothing before it to continue.
    const firstHeader = articles[0]?.querySelector('header');
    expect(firstHeader?.querySelector('.lumen-transcript-speaker-name')?.textContent).toBe(
      'Known person'
    );
    expect(firstHeader?.querySelector('.lumen-speaker-avatar')).not.toBeNull();
    expect(firstHeader?.querySelector('button')).not.toBeNull();

    // The unattributed block between them is unaffected — its own distinct
    // block, its own standalone identity, never absorbed or renamed
    // (LUM-0230).
    const unknownHeader = articles[1]?.querySelector('header');
    expect(unknownHeader?.querySelector('.lumen-transcript-speaker-name')?.textContent).toBe(
      'Unknown speaker'
    );
    // No `speakerId`, so the identity renders the plain dot rather than an
    // avatar (`TranscriptParagraphSpeakerIdentity`) — still its own, unaffected
    // identity chrome, just not an avatar specifically.
    expect(unknownHeader?.querySelector('.lumen-transcript-turn-dot')).not.toBeNull();

    // The returning block suppresses the repeated name and avatar...
    const continuationHeader = articles[2]?.querySelector('header');
    expect(continuationHeader?.querySelector('.lumen-transcript-speaker-name')).toBeNull();
    expect(continuationHeader?.querySelector('.lumen-speaker-avatar')).toBeNull();
    // ...the block-level "change speaker for this block" control goes with
    // the suppressed identity (the per-line control on its own first line is
    // unaffected — a different, already-wired seam this component does not
    // touch)...
    expect(continuationHeader?.querySelector('button')).toBeNull();
    // ...a single-line continuation (this fixture: nothing follows turn-c in
    // its own paragraph) shows no VISIBLE time in the header at all — the
    // first line's own per-line meta one row down already prints this exact
    // timestamp, and the header must not print it a second time...
    expect(continuationHeader?.querySelector('.lumen-transcript-time')).toBeNull();
    // ...but its COMPUTED accessible name (content, not an attribute — a
    // `<header>` inside `<article>` maps to role `generic`, and ARIA
    // prohibits naming `generic` via `aria-label`) is non-empty and still
    // names the speaker AND the time, so a screen reader hears whose
    // speech — and when — it is even though nothing is printed on screen.
    const computedName = continuationHeader ? accessibleText(continuationHeader).trim() : '';
    expect(computedName).toBe('Known person, continued at 00:2.6');
    expect(container.querySelector('article')?.getAttribute('aria-labelledby')).toBe(
      firstHeader?.id
    );
  });

  it('qualifies the accessible continuation position when timing is estimated', () => {
    renderRows(
      markSpeakerContinuations(bridgingRows, identities),
      identities,
      names,
      undefined,
      undefined,
      true
    );
    const header = container.querySelectorAll('article')[2]?.querySelector('header');
    expect(header ? accessibleText(header).trim() : '').toBe(
      'Known person, continued at estimated position 00:2.6'
    );
    expect(header?.querySelector('.lumen-transcript-time')).toBeNull();
  });

  it('never renders as a continuation when nothing was fed the continuation pass', () => {
    // The same shape, but never run through `markSpeakerContinuations` — the
    // exact input shape `TranscriptParagraph` sees when a surface has not (or
    // not yet) computed the flag. Every paragraph must still print its own
    // header, since suppressing one here would assert a continuation the
    // projection was never told about.
    renderRows(bridgingRows, identities, names);

    const headers = Array.from(
      container.querySelectorAll('.lumen-transcript-speaker-name'),
      (element) => element.textContent
    );
    expect(headers).toEqual(['Known person', 'Unknown speaker', 'Known person']);
  });
});
