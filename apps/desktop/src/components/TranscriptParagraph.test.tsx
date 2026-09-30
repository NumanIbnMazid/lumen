// @vitest-environment happy-dom
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act, createRef } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { type Sentence, speakerColor } from '../lib/transcript.js';
import { projectTranscriptParagraphs } from '../lib/transcriptParagraphs.js';
import { TranscriptParagraph } from './TranscriptParagraph.js';
import type { TranscriptSpeakerCorrectionUi } from './TranscriptSpeakerAssignMenu.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/**
 * Resolved from THIS file, never from `process.cwd()`.
 *
 * The two CSS assertions below used `resolve(process.cwd(), 'src/index.css')`,
 * which only exists when vitest is started from `apps/desktop`. Running the
 * same suite from the repo root made both throw ENOENT, so the workspace run
 * reported two accessibility failures that are not defects — an audit counted
 * 19 where there were 17. The path a test reads must not depend on which
 * directory the runner was launched from.
 */
const INDEX_CSS = readFileSync(
  resolve(dirname(fileURLToPath(import.meta.url)), '../index.css'),
  'utf8'
);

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

function sentence(
  id: string,
  speakerId: string,
  text: string,
  startMs: number,
  isComplete = true
): Sentence {
  return {
    id,
    turnKey: id,
    speakerId,
    startMs,
    endMs: startMs + 2_000,
    text,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete,
  };
}

function renderParagraphs(
  rows: Sentence[],
  identities: ReadonlyMap<string, string> | undefined,
  correction: TranscriptSpeakerCorrectionUi,
  onGetLineProps?: () => void,
  isLiveTail = false
) {
  const order = Array.from(
    new Set(
      rows.map((row) => row.speakerId).filter((speakerId): speakerId is string => !!speakerId)
    )
  );
  const paragraphs = projectTranscriptParagraphs(rows, identities);
  act(() => {
    root.render(
      paragraphs.map((paragraph) => (
        <TranscriptParagraph
          key={paragraph.key}
          paragraph={paragraph}
          getLineProps={({ sentence: row }) => {
            onGetLineProps?.();
            return {
              sentence: row,
              speakerName: 'Known person',
              color: speakerColor(row.speakerId, order),
              order,
              displayMs: row.startMs,
              formatTime: (ms) => `00:${String(ms / 1_000).padStart(2, '0')}`,
              isLatest: false,
              isSpeakingNow: false,
              isLiveTail,
              speakerCorrection: correction,
            };
          }}
        />
      ))
    );
  });
}

describe('TranscriptParagraph header speaker', () => {
  /**
   * Finding 5, owner report: "Speaker changeable only line-by-line; should be
   * changeable from the root."
   *
   * The name at the top of a block is that root — it stands for every line
   * under it. It rendered as an inert `<span>` with `pointer-events-none`
   * while each line below carried its own picker, so a reader who clicked it
   * got nothing and had to fix the block one row at a time.
   */
  it('opens one correction for the whole block, spanning first line to last', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'First line.', 2_000),
      sentence('turn-b', 'cluster-a', 'Second line.', 5_000),
      sentence('turn-c', 'cluster-a', 'Third line.', 8_000),
    ];
    const onOpenBlock = vi.fn();
    renderParagraphs(rows, undefined, {
      openSentenceId: null,
      openBlockSentenceId: null,
      onOpen: vi.fn(),
      onOpenBlock,
    });

    const header = container.querySelector('header');
    const control = header?.querySelector<HTMLButtonElement>('button');
    expect(control, 'the block header speaker name must be operable').toBeTruthy();
    expect(control?.textContent).toBe('Known person');
    expect(control?.getAttribute('title')).toBe('Change speaker for all 3 lines here');

    act(() => control?.click());
    expect(onOpenBlock).toHaveBeenCalledTimes(1);
    const [block] = onOpenBlock.mock.calls[0] as [
      { sentence: Sentence; endMs: number; lineCount: number },
    ];
    expect(block.sentence.id).toBe('turn-a');
    expect(block.sentence.startMs).toBe(2_000);
    // The block ends where its LAST line ends, not its first.
    expect(block.endMs).toBe(10_000);
    expect(block.lineCount).toBe(3);
  });

  it('counts only the lines under this header, not the whole transcript', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'Mine.', 2_000),
      sentence('turn-b', 'cluster-b', 'Theirs.', 5_000),
      sentence('turn-c', 'cluster-b', 'Theirs again.', 8_000),
    ];
    const onOpenBlock = vi.fn();
    renderParagraphs(rows, undefined, {
      openSentenceId: null,
      openBlockSentenceId: null,
      onOpen: vi.fn(),
      onOpenBlock,
    });

    const headers = container.querySelectorAll('header');
    expect(headers).toHaveLength(2);
    expect(headers[0]?.querySelector('button')?.getAttribute('title')).toBe(
      'Change speaker for this line'
    );
    expect(headers[1]?.querySelector('button')?.getAttribute('title')).toBe(
      'Change speaker for all 2 lines here'
    );
  });

  /**
   * The block picker is anchored to the block's first line. If both controls
   * read the same id, that line's own badge would also report itself expanded
   * and a screen reader would announce two open menus where there is one.
   */
  it("does not mark the first line's own control expanded when the block picker is open", () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'First line.', 2_000),
      sentence('turn-b', 'cluster-a', 'Second line.', 5_000),
    ];
    renderParagraphs(rows, undefined, {
      openSentenceId: null,
      openBlockSentenceId: 'turn-a',
      // A block is identified by its first line AND the end of its span, so a
      // merged line cannot be mistaken for its own paragraph's header
      // (LUM-0233). The header's block covers the whole paragraph.
      openBlockEndMs: rows[1]?.endMs ?? null,
      onOpen: vi.fn(),
      onOpenBlock: vi.fn(),
    });

    const header = container.querySelector('header');
    expect(header?.querySelector('button')?.getAttribute('aria-expanded')).toBe('true');
    const lineControl = container.querySelector<HTMLButtonElement>(
      '[data-transcript-line-correction="turn-a"]'
    );
    expect(lineControl?.getAttribute('aria-expanded')).toBe('false');
  });

  /**
   * The block is still named by its header (LUM-0194), and that name is
   * computed by walking the header's subtree — where a descendant's own
   * `aria-label` wins. So the control in there must not carry one, or every
   * block in the transcript would announce "… Change speaker for all 2 lines
   * here" as part of its name.
   */
  it('names the block by speaker and time, not by what its controls do', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'First line.', 2_000),
      sentence('turn-b', 'cluster-a', 'Second line.', 5_000),
    ];
    renderParagraphs(rows, undefined, {
      openSentenceId: null,
      openBlockSentenceId: null,
      onOpen: vi.fn(),
      onOpenBlock: vi.fn(),
    });

    const article = container.querySelector('article');
    const header = container.querySelector('header');
    expect(article?.getAttribute('aria-labelledby')).toBe(header?.id);
    // Nothing inside the header may override that name with its own.
    for (const el of header?.querySelectorAll('[aria-label]') ?? []) {
      expect(el.getAttribute('aria-label')).not.toContain('Change speaker');
    }
    // "KP" is the avatar's initials, which the header already rendered.
    expect((header?.textContent ?? '').trim()).toBe('KPKnown person:00:02–00:05');
  });

  /**
   * A surface that has not wired the block handler keeps the header exactly as
   * it shipped, rather than showing a control that does nothing.
   */
  it('leaves the header inert when the surface offers no block handler', () => {
    const rows = [sentence('turn-a', 'cluster-a', 'Only line.', 2_000)];
    renderParagraphs(rows, undefined, { openSentenceId: null, onOpen: vi.fn() });
    expect(container.querySelector('header')?.querySelector('button')).toBeNull();
  });
});

describe('TranscriptParagraph', () => {
  it('preserves the focused immutable correction target through a late profile-link regroup', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'First stable line.', 2_000),
      sentence('turn-b', 'cluster-b', 'Focused stable line.', 5_000),
      sentence('turn-c', 'cluster-b', 'Third stable line.', 8_000),
    ];
    const onOpen = vi.fn();
    const correction = { openSentenceId: null, onOpen };

    renderParagraphs(rows, undefined, correction);
    expect(container.querySelectorAll('article')).toHaveLength(2);
    const beforeLine = container.querySelector<HTMLElement>('[data-transcript-line-key="turn-b"]');
    const beforeControl = beforeLine?.querySelector<HTMLButtonElement>(
      '[data-transcript-line-correction="turn-b"]'
    );
    const beforeContract = {
      id: beforeLine?.id,
      text: beforeLine?.textContent,
      startMs: beforeLine?.dataset.startMs,
      endMs: beforeLine?.dataset.endMs,
      controlId: beforeControl?.id,
      controlName: beforeControl?.getAttribute('aria-label'),
    };
    act(() => beforeControl?.focus());
    expect(document.activeElement).toBe(beforeControl);

    renderParagraphs(
      rows,
      new Map([
        ['cluster-a', 'profile:known'],
        ['cluster-b', 'profile:known'],
      ]),
      correction
    );

    expect(container.querySelectorAll('article')).toHaveLength(1);
    const afterLine = container.querySelector<HTMLElement>('[data-transcript-line-key="turn-b"]');
    const afterControl = afterLine?.querySelector<HTMLButtonElement>(
      '[data-transcript-line-correction="turn-b"]'
    );
    expect({
      id: afterLine?.id,
      text: afterLine?.textContent,
      startMs: afterLine?.dataset.startMs,
      endMs: afterLine?.dataset.endMs,
      controlId: afterControl?.id,
      controlName: afterControl?.getAttribute('aria-label'),
    }).toEqual(beforeContract);
    expect(document.activeElement).toBe(afterControl);
    act(() => afterControl?.click());
    expect(onOpen).toHaveBeenCalledWith(rows[1], expect.any(DOMRect));
  });

  it('updates an in-flight fragment to final text without replacing its stable line element', () => {
    const partial = sentence('turn-live', 'cluster-live', 'Words are arriving', 12_000, false);
    const correction = { openSentenceId: null, onOpen: vi.fn() };
    renderParagraphs([partial], undefined, correction, undefined, true);
    const before = container.querySelector<HTMLElement>('[data-transcript-line-key="turn-live"]');
    expect(before?.querySelector('.transcript-cursor')).not.toBeNull();

    const final = sentence('turn-live', 'cluster-live', 'Words are arriving.', 12_000, true);
    renderParagraphs([final], undefined, correction, undefined, true);
    const after = container.querySelector<HTMLElement>('[data-transcript-line-key="turn-live"]');

    expect(after).toBe(before);
    expect(after?.textContent).toContain('Words are arriving.');
    expect(after?.querySelector('.transcript-cursor')).toBeNull();
    expect(after?.id).toBe('transcript-line-turn-live');
  });

  it('shows no typing cursor or Live badge on a finished line that lacks final punctuation', () => {
    // A saved transcript, or a committed live line above the tail: the vendor
    // simply did not end the sentence with a full stop. Nothing is arriving.
    const unpunctuated = sentence(
      'turn-done',
      'cluster-live',
      'and then we stopped',
      12_000,
      false
    );
    const correction = { openSentenceId: null, onOpen: vi.fn() };
    renderParagraphs([unpunctuated], undefined, correction);
    const line = container.querySelector<HTMLElement>('[data-transcript-line-key="turn-done"]');
    expect(line?.textContent).toContain('and then we stopped');
    expect(line?.querySelector('.transcript-cursor')).toBeNull();
    expect(container.querySelector('.lumen-pill-live')).toBeNull();
  });

  it('never steals focus from a different connected control after render-time capture', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'First line.', 2_000),
      sentence('turn-b', 'cluster-b', 'Second line.', 5_000),
    ];
    const correction = { openSentenceId: null, onOpen: vi.fn() };
    renderParagraphs(rows, undefined, correction);
    const oldControl = container.querySelector<HTMLButtonElement>(
      '[data-transcript-line-correction="turn-b"]'
    );
    act(() => oldControl?.focus());

    const externalControl = document.createElement('button');
    externalControl.textContent = 'External action';
    document.body.appendChild(externalControl);
    let movedFocus = false;
    renderParagraphs(
      rows,
      new Map([
        ['cluster-a', 'profile:known'],
        ['cluster-b', 'profile:known'],
      ]),
      correction,
      () => {
        if (movedFocus) return;
        movedFocus = true;
        externalControl.focus();
      }
    );

    expect(document.activeElement).toBe(externalControl);
    externalControl.remove();
  });

  it('does not restore when the captured target survived and focus became unset', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'First line.', 2_000),
      sentence('turn-b', 'cluster-a', 'Second line.', 5_000),
    ];
    const correction = { openSentenceId: null, onOpen: vi.fn() };
    renderParagraphs(rows, undefined, correction);
    const oldControl = container.querySelector<HTMLButtonElement>(
      '[data-transcript-line-correction="turn-b"]'
    );
    act(() => oldControl?.focus());

    const transientControl = document.createElement('button');
    document.body.appendChild(transientControl);
    let clearedFocus = false;
    renderParagraphs(rows, undefined, correction, () => {
      if (clearedFocus) return;
      clearedFocus = true;
      transientControl.focus();
      transientControl.remove();
    });

    expect(document.activeElement).not.toBe(oldControl);
    expect(oldControl?.isConnected).toBe(true);
  });

  it('ships at least 24px targets for time, clip, and correction controls', () => {
    const targetRule = INDEX_CSS.match(
      /\.lumen-transcript-paragraph-line-meta \.lumen-transcript-time--clickable,[\s\S]*?\.lumen-transcript-paragraph-line-meta \.lumen-transcript-paragraph-clip-action,[\s\S]*?\.lumen-transcript-paragraph-line-meta \.lumen-transcript-continuation-speaker-action\s*\{([^}]*)\}/
    )?.[1];
    expect(targetRule).toBeDefined();
    if (!targetRule) return;
    expect(targetRule).toContain('min-width: 1.5rem');
    expect(targetRule).toContain('min-height: 1.5rem');
  });

  it('ships wrapping and single-column narrow rules for 400% zoom reflow', () => {
    expect(INDEX_CSS).toMatch(/\.lumen-transcript-paragraph-line-meta\s*\{[^}]*flex-wrap:\s*wrap/);
    expect(INDEX_CSS).toMatch(
      /@media\s*\(max-width:\s*30rem\)\s*\{[\s\S]*?\.lumen-transcript-paragraph-line\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)/
    );
  });

  // LUM-0302: the recording window (380px) spent a quarter of its width and a
  // third of its rows on space no toolbar ever used.
  it('keeps a wrapped line aligned: every row gets the text padding, not just the first', () => {
    const rule = INDEX_CSS.match(/\.lumen-transcript-paragraph-line-text\s*\{([^}]*)\}/)?.[1];
    expect(rule).toMatch(/-webkit-box-decoration-break:\s*clone/);
    expect(rule).toMatch(/(^|[^-])box-decoration-break:\s*clone/);
  });

  it('reserves the toolbar margin only on a line that has actions', () => {
    const css = INDEX_CSS.replace(/\/\*[\s\S]*?\*\//g, '');
    const margins = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)]
      .filter((rule) => /padding-right:\s*5\.5rem/.test(rule[2] ?? ''))
      .map((rule) => (rule[1] ?? '').replace(/\s+/g, ' ').trim());
    expect(margins).toEqual([
      '.lumen-transcript-semantic-paragraph:has(.lumen-transcript-line-actions) .lumen-transcript-paragraph-line-body',
    ]);
  });

  it('drops the toolbar margin in the one-column narrow layout, where the toolbar sits on the time row', () => {
    const narrow = INDEX_CSS.match(/@media\s*\(max-width:\s*30rem\)\s*\{([\s\S]*?)\n\}/)?.[1];
    expect(narrow).toMatch(
      /\.lumen-transcript-semantic-paragraph:has\(\.lumen-transcript-line-actions\)\s*\.lumen-transcript-paragraph-line-body\s*\{[^}]*padding-right:\s*0/
    );
  });

  it('keeps a caption without actions on one row in a narrow window with a mouse', () => {
    expect(INDEX_CSS).toMatch(
      /@media\s*\(max-width:\s*30rem\)\s*and\s*\(hover:\s*hover\)\s*and\s*\(pointer:\s*fine\)\s*\{\s*\.lumen-transcript-semantic-paragraph:not\(:has\(\.lumen-transcript-line-actions\)\)\s*\.lumen-transcript-paragraph-line\s*\{[^}]*grid-template-columns:\s*minmax\(3\.25rem,\s*auto\)\s*minmax\(0,\s*1fr\)/
    );
  });
});

describe('TranscriptParagraph re-flow — LUM-0233', () => {
  /**
   * A merged display line spans more than one immutable turn, so the one
   * correction control it shows must move every turn it covers — the same
   * contract LUM-0228 already gives the paragraph header, reused here at line
   * granularity via the same `onOpenBlock` callback.
   */
  it('opens a block-scoped correction covering every turn a merged line covers', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'Sentence making are not', 2_000, false),
      sentence('turn-b', 'cluster-a', 'correct.', 5_000),
      sentence('turn-c', 'cluster-a', 'A fresh sentence follows.', 8_000),
    ];
    const onOpenBlock = vi.fn();
    renderParagraphs(rows, undefined, {
      openSentenceId: null,
      openBlockSentenceId: null,
      onOpen: vi.fn(),
      onOpenBlock,
    });

    // The mid-sentence pair prints as one row; the third line, which ends on
    // its own sentence, stays separate.
    const lines = container.querySelectorAll('[data-transcript-line-key]');
    expect(lines).toHaveLength(2);
    expect(lines[0]?.textContent).toContain('Sentence making are not correct.');

    const mergedControl = lines[0]?.querySelector<HTMLButtonElement>(
      '[data-transcript-line-correction]'
    );
    expect(mergedControl?.getAttribute('title')).toBe('Change speaker for these 2 lines');

    act(() => mergedControl?.click());

    expect(onOpenBlock).toHaveBeenCalledTimes(1);
    const [block] = onOpenBlock.mock.calls[0] as [
      { sentence: Sentence; endMs: number; lineCount: number },
    ];
    // The first covered turn anchors the picker's "who is this now" state...
    expect(block.sentence.id).toBe('turn-a');
    // ...and the span reaches exactly the merged pair's own end, not the
    // separate third line's.
    expect(block.endMs).toBe(rows[1]?.endMs);
    expect(block.lineCount).toBe(2);
  });

  /**
   * A block used to be identified by its first line's id alone. Once a
   * paragraph's lines could merge (LUM-0233), a merge group that starts on the
   * paragraph's own first line shares that id with the header, and both
   * controls announced themselves as expanded while only one menu was open.
   * The span's end separates them: the header covers the whole paragraph, the
   * merged line only its own group.
   */
  it('marks only one control expanded when a merge group starts the paragraph', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'Sentence making are not', 2_000, false),
      sentence('turn-b', 'cluster-a', 'correct.', 5_000),
      sentence('turn-c', 'cluster-a', 'A fresh sentence follows.', 8_000),
    ];
    // The header's block picker is open: same first line, but the span reaches
    // the paragraph's end rather than the merged pair's.
    renderParagraphs(rows, undefined, {
      openSentenceId: null,
      openBlockSentenceId: 'turn-a',
      openBlockEndMs: rows[2]?.endMs ?? null,
      onOpen: vi.fn(),
      onOpenBlock: vi.fn(),
    });

    const expanded = container.querySelectorAll('[aria-expanded="true"]');
    expect(expanded).toHaveLength(1);
    // ...and it is the header's control, not the merged line's.
    const mergedControl = container
      .querySelectorAll('[data-transcript-line-key]')[0]
      ?.querySelector<HTMLButtonElement>('[data-transcript-line-correction]');
    expect(mergedControl?.getAttribute('aria-expanded')).toBe('false');
  });

  it('leaves two sentence-terminated lines separate, each with its own line-scoped control', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'First line.', 2_000),
      sentence('turn-b', 'cluster-a', 'Second line.', 5_000),
    ];
    const onOpen = vi.fn();
    renderParagraphs(rows, undefined, { openSentenceId: null, onOpen });

    const lines = container.querySelectorAll('[data-transcript-line-key]');
    expect(lines).toHaveLength(2);
    const secondControl = lines[1]?.querySelector<HTMLButtonElement>(
      '[data-transcript-line-correction]'
    );
    expect(secondControl?.getAttribute('title')).toBe('Change speaker for this line');
    act(() => secondControl?.click());
    expect(onOpen).toHaveBeenCalledWith(rows[1], expect.any(DOMRect));
  });

  /**
   * A surface that has not wired `onOpenBlock` cannot correct only the first
   * of several merged turns and call it done — that would silently misfire
   * on the rest. It keeps this row exactly as inert as an unwired header.
   */
  it('renders no correction control on a merged line when the surface has not wired onOpenBlock', () => {
    const rows = [
      sentence('turn-a', 'cluster-a', 'Unfinished', 2_000, false),
      sentence('turn-b', 'cluster-a', 'closed.', 5_000),
    ];
    renderParagraphs(rows, undefined, { openSentenceId: null, onOpen: vi.fn() });

    const lines = container.querySelectorAll('[data-transcript-line-key]');
    expect(lines).toHaveLength(1);
    expect(lines[0]?.querySelector('[data-transcript-line-correction]')).toBeNull();
  });
});

describe('a short unnamed reply (LUM-0307)', () => {
  const correction: TranscriptSpeakerCorrectionUi = {
    openSentenceId: null,
    openBlockSentenceId: null,
    onOpen: vi.fn(),
    onOpenBlock: vi.fn(),
  };
  const unnamed = (id: string, text: string, startMs: number): Sentence => ({
    ...sentence(id, 'unused', text, startMs),
    speakerId: null,
  });

  it('takes one quiet row: its heading is for screen readers only, its line keeps its action', () => {
    renderParagraphs(
      [
        sentence('a', 'cluster-a', 'Let us move the release to Friday.', 0),
        unnamed('r', 'Yes.', 3_000),
        sentence('b', 'cluster-b', 'I will update the plan.', 4_000),
      ],
      undefined,
      correction
    );
    const articles = Array.from(container.querySelectorAll('article'));
    expect(articles).toHaveLength(3);
    const reply = articles[1];
    expect(reply?.classList.contains('lumen-transcript-paragraph-row--brief-reply')).toBe(true);
    const header = reply?.querySelector('header');
    expect(header?.className).toBe('sr-only');
    expect(reply?.getAttribute('aria-labelledby')).toBe(header?.id);
    // Nothing focusable hides in the visually hidden heading.
    expect(header?.querySelector('button, [tabindex]')).toBeNull();
    // The line's own change-speaker action still fixes it.
    expect(reply?.querySelector('[data-transcript-line-correction]')).not.toBeNull();
    expect(articles[0]?.classList.contains('lumen-transcript-paragraph-row--brief-reply')).toBe(
      false
    );
    expect(articles[2]?.classList.contains('lumen-transcript-paragraph-row--brief-reply')).toBe(
      false
    );
  });

  it('keeps the heading for an unnamed line of three words or more', () => {
    renderParagraphs([unnamed('r', 'Yes, go ahead.', 3_000)], undefined, correction);
    const article = container.querySelector('article');
    expect(article?.classList.contains('lumen-transcript-paragraph-row--brief-reply')).toBe(false);
    expect(article?.querySelector('header')?.className).toContain(
      'lumen-transcript-paragraph-owner'
    );
  });

  it('leaves the streaming tail alone, so a line never changes shape while its words arrive', () => {
    const [paragraph] = projectTranscriptParagraphs([unnamed('tail', 'Yes.', 3_000)]);
    if (!paragraph) throw new Error('no paragraph');
    act(() => {
      root.render(
        <TranscriptParagraph
          paragraph={paragraph}
          getLineProps={({ sentence: row }) => ({
            sentence: row,
            speakerName: 'Unknown speaker',
            color: speakerColor(null, []),
            order: [],
            displayMs: row.startMs,
            formatTime: () => '00:03',
            isLatest: true,
            isSpeakingNow: true,
            isLiveTail: true,
            liveTextRef: createRef<HTMLSpanElement>(),
            speakerCorrection: correction,
          })}
        />
      );
    });
    expect(
      container
        .querySelector('article')
        ?.classList.contains('lumen-transcript-paragraph-row--brief-reply')
    ).toBe(false);
  });

  it('styles the reply quietly, with a marker that is not read out but stays visible', () => {
    // The plain form first, for WebKit before Safari 17.4, which drops the
    // declaration with alternative text; the marker in the secondary text colour.
    expect(INDEX_CSS).toMatch(
      /\.lumen-transcript-paragraph-row--brief-reply \.lumen-transcript-paragraph-line-text::before \{[^}]*content: "\?";\s*content: "\?" \/ "";[^}]*border: 1px dashed currentColor;[^}]*color: var\(--lumen-text-secondary\)/
    );
    expect(INDEX_CSS).toMatch(
      /\.lumen-transcript-paragraph-row--brief-reply \.lumen-transcript-paragraph-line-text \{[^}]*color: var\(--lumen-text-secondary\)/
    );
  });
});
