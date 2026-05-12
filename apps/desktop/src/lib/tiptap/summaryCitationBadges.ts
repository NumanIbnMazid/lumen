/**
 * TipTap extension that paints clickable "jump to audio" / "jump to
 * transcript" badges next to inline `[MM:SS-MM:SS]` citations in the
 * recap editor.
 *
 * Implementation notes:
 *   - Uses ProseMirror `Decoration.widget` so the underlying document
 *     is never mutated. The save path (`sync_summary_document`) sees
 *     identical Markdown before and after the badges are drawn. The
 *     citation text itself stays in the document — the badges sit to
 *     the **right** of the closing bracket.
 *   - Decorations are rebuilt on every transaction. The doc has at most
 *     a few dozen bullets in practice so this is cheap; we skip
 *     re-rendering when neither the doc nor the selection changed
 *     (`Transaction.docChanged === false && !tr.selectionSet`).
 *   - Callbacks (`onJumpAudio`, `onJumpTranscript`) are read live from
 *     the plugin spec so the parent can change them without
 *     re-creating the editor.
 *   - Click handlers `stopPropagation` so TipTap doesn't move the
 *     cursor when a badge is clicked.
 */

import { Plugin, PluginKey } from '@tiptap/pm/state';
import { Decoration, DecorationSet } from '@tiptap/pm/view';
// `@tiptap/react` re-exports everything from `@tiptap/core` (see its `index.d.ts`:
// `export * from '@tiptap/core'`), so we pull `Extension` from the React package
// to keep TipTap imports unified across this codebase.
import { Extension } from '@tiptap/react';
import {
  type ParsedCitation,
  formatCitationRange,
  parseTimestampCitations,
} from '../summaryTimestampCitations.js';

export interface SummaryCitationBadgesOptions {
  /** Called with the citation's start time (ms) when the user clicks 🔊. */
  onJumpAudio: (ms: number) => void;
  /** Called with the citation's start time (ms) when the user clicks 📜. */
  onJumpTranscript: (ms: number) => void;
}

const PLUGIN_KEY = new PluginKey('summaryCitationBadges');

function makeBadgeDom(parsed: ParsedCitation, options: SummaryCitationBadgesOptions): HTMLElement {
  const wrap = document.createElement('span');
  wrap.className = 'recap-citation-badges';
  wrap.setAttribute('contenteditable', 'false');
  wrap.setAttribute('data-recap-citation', parsed.rawText);
  // First range drives the jump targets. If the model wrote multiple
  // ranges in one bracket we still use the earliest start as the
  // primary jump — that matches the user's mental model of "go to
  // where this bullet first started".
  const primary = parsed.ranges[0];
  if (!primary) return wrap;
  const startMs = primary.startMs;
  const labelText = parsed.ranges.map(formatCitationRange).join(', ');

  const audioBtn = document.createElement('button');
  audioBtn.type = 'button';
  audioBtn.className = 'recap-citation-badge recap-citation-badge--audio';
  audioBtn.setAttribute('aria-label', `Jump to audio playback at ${labelText}`);
  audioBtn.title = `Jump to audio playback (${labelText})`;
  audioBtn.innerHTML = audioIconSvg();
  audioBtn.addEventListener('mousedown', (event) => {
    // Prevent the editor from selecting/clearing the selection on press.
    event.preventDefault();
    event.stopPropagation();
  });
  audioBtn.addEventListener('click', (event) => {
    event.preventDefault();
    event.stopPropagation();
    options.onJumpAudio(startMs);
  });

  const transcriptBtn = document.createElement('button');
  transcriptBtn.type = 'button';
  transcriptBtn.className = 'recap-citation-badge recap-citation-badge--transcript';
  transcriptBtn.setAttribute('aria-label', `Jump to transcript at ${labelText}`);
  transcriptBtn.title = `Jump to transcript (${labelText})`;
  transcriptBtn.innerHTML = transcriptIconSvg();
  transcriptBtn.addEventListener('mousedown', (event) => {
    event.preventDefault();
    event.stopPropagation();
  });
  transcriptBtn.addEventListener('click', (event) => {
    event.preventDefault();
    event.stopPropagation();
    options.onJumpTranscript(startMs);
  });

  wrap.appendChild(audioBtn);
  wrap.appendChild(transcriptBtn);
  return wrap;
}

/**
 * Audio (speaker / waveform) icon. Inline SVG so the badge is theme-
 * aware via `currentColor` and doesn't drag in an icon library just
 * for two glyphs.
 */
function audioIconSvg(): string {
  return [
    '<svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true" focusable="false">',
    '<path d="M4 6h2l3-2v8L6 10H4z" fill="currentColor" />',
    '<path d="M11 5.5a3.5 3.5 0 010 5" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />',
    '<path d="M12.8 4a5.5 5.5 0 010 8" fill="none" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" opacity="0.7" />',
    '</svg>',
  ].join('');
}

/**
 * Transcript (text-lines) icon. Three small lines suggesting a list of
 * spoken sentences.
 */
function transcriptIconSvg(): string {
  return [
    '<svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true" focusable="false">',
    '<rect x="3" y="3.5" width="10" height="1.4" rx="0.7" fill="currentColor" />',
    '<rect x="3" y="7.3" width="10" height="1.4" rx="0.7" fill="currentColor" />',
    '<rect x="3" y="11.1" width="6"  height="1.4" rx="0.7" fill="currentColor" />',
    '</svg>',
  ].join('');
}

/**
 * Build the decoration set for the current document state.
 *
 * We walk text nodes via `descendants` and for each citation found we
 * place ONE widget decoration at the position immediately after the
 * closing `]`. ProseMirror handles positioning even as the user types
 * inside the same line.
 */
function buildDecorations(
  doc: import('@tiptap/pm/model').Node,
  options: SummaryCitationBadgesOptions
): DecorationSet {
  const widgets: Decoration[] = [];
  doc.descendants((node, pos) => {
    if (!node.isText || !node.text) return undefined;
    const citations = parseTimestampCitations(node.text);
    if (citations.length === 0) return undefined;
    for (const c of citations) {
      // `pos` is the position **before** the text node; the citation
      // starts at `pos + c.index` and ends at `pos + c.index + c.length`.
      const widgetPos = pos + c.index + c.length;
      widgets.push(
        Decoration.widget(widgetPos, () => makeBadgeDom(c, options), {
          side: 1,
          // Tag the decoration so the editor view can dedupe; same
          // tag at the same position is reused on rebuild.
          key: `cite:${widgetPos}:${c.rawText}`,
          // `ignoreSelection: true` keeps caret navigation natural.
          ignoreSelection: true,
        })
      );
    }
    return undefined;
  });
  return DecorationSet.create(doc, widgets);
}

export const SummaryCitationBadges = Extension.create<SummaryCitationBadgesOptions>({
  name: 'summaryCitationBadges',

  addOptions() {
    return {
      onJumpAudio: () => {},
      onJumpTranscript: () => {},
    };
  },

  addProseMirrorPlugins() {
    const options = this.options;
    return [
      new Plugin({
        key: PLUGIN_KEY,
        state: {
          init(_config, { doc }) {
            return buildDecorations(doc, options);
          },
          apply(tr, oldSet) {
            if (!tr.docChanged) return oldSet.map(tr.mapping, tr.doc);
            return buildDecorations(tr.doc, options);
          },
        },
        props: {
          decorations(state) {
            return this.getState(state);
          },
        },
      }),
    ];
  },
});
