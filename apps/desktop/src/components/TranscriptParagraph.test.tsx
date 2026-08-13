// @vitest-environment happy-dom
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act } from 'react';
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
  onGetLineProps?: () => void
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
              speakerCorrection: correction,
            };
          }}
        />
      ))
    );
  });
}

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
    renderParagraphs([partial], undefined, correction);
    const before = container.querySelector<HTMLElement>('[data-transcript-line-key="turn-live"]');
    expect(before?.querySelector('.transcript-cursor')).not.toBeNull();

    const final = sentence('turn-live', 'cluster-live', 'Words are arriving.', 12_000, true);
    renderParagraphs([final], undefined, correction);
    const after = container.querySelector<HTMLElement>('[data-transcript-line-key="turn-live"]');

    expect(after).toBe(before);
    expect(after?.textContent).toContain('Words are arriving.');
    expect(after?.querySelector('.transcript-cursor')).toBeNull();
    expect(after?.id).toBe('transcript-line-turn-live');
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
});
