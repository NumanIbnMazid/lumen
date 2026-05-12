/**
 * TipTap extension that turns inline `[MM:SS-MM:SS]` citations in the
 * recap editor into compact, clickable jump pills — one pill per
 * **range** — and hides the raw bracket text so the recap stays clean.
 *
 * Visibility:
 *   - The pills are **off by default** (`enabled: false`). The recap
 *     toolbar's eye toggle flips them on; persistence is the toolbar's
 *     responsibility. Even when the pills are off, the raw bracket
 *     text stays hidden via the inline decoration, so toggling off
 *     simply makes the recap timestamp-free.
 *
 * Visual contract:
 *   - The original `[00:24-02:17, 44:26-45:02]` text in the document is
 *     wrapped in a `display: none` inline decoration so the bracket
 *     and its commas are not painted on screen.
 *   - In its place we emit one **labelled pill** per range, in source
 *     order. Each pill shows the formatted range (`00:24-02:17`) and
 *     has two compact icon affordances on the right: a speaker glyph
 *     (jump to Audio Playback) and a transcript glyph (jump to Echo /
 *     Transcript). A multi-range citation reads as
 *     `[hidden][pill 1][pill 2][pill N]`, which is far easier to scan
 *     than a single pill that secretly hides multiple times.
 *
 * Implementation notes:
 *   - Uses ProseMirror `Decoration.widget` (for the pills) and
 *     `Decoration.inline` (for hiding the bracket text). The
 *     underlying document is never mutated — `sync_summary_document`
 *     sees identical Markdown before and after the pills are drawn,
 *     so the LLM-generated `[MM:SS-...]` text continues to round-trip
 *     correctly through every save and reload.
 *   - Decorations are rebuilt on every doc-changing transaction; the
 *     recap has at most a few dozen bullets so this is cheap.
 *   - Callbacks (`onJumpAudio`, `onJumpTranscript`) are read live from
 *     the extension options so the parent can swap them without
 *     tearing down the editor.
 *   - Click handlers `preventDefault` + `stopPropagation` so TipTap
 *     does not move the caret when a pill is clicked.
 */

import { DOMSerializer } from '@tiptap/pm/model';
import { Plugin, PluginKey } from '@tiptap/pm/state';
import { Decoration, DecorationSet } from '@tiptap/pm/view';
// `@tiptap/react` re-exports everything from `@tiptap/core` (see its
// `index.d.ts`: `export * from '@tiptap/core'`), so we pull `Extension`
// from the React package to keep TipTap imports unified across this
// codebase.
import { Extension } from '@tiptap/react';
import {
  type ParsedCitation,
  formatCitationRange,
  parseTimestampCitations,
  stripTimestampCitations,
} from '../summaryTimestampCitations.js';

/**
 * Pure, DOM-free description of the pill cluster the extension will
 * paint for a given citation. Extracting this lets the rendering logic
 * stay testable without a browser environment (vitest runs without
 * jsdom in this project).
 */
export interface CitationPillSpec {
  /** Display label inside the pill (`00:24-02:17`, `1:12:05`, etc.). */
  label: string;
  /** Audio-jump target time in ms. */
  startMs: number;
  /** Original `range.label` from the parser — useful for `aria-label`. */
  rangeLabel: string;
}

export interface CitationClusterSpec {
  /** The full matched `[…]` substring for `data-recap-citation` / aria. */
  rawText: string;
  /** One spec per range; one pill is rendered per spec. */
  pills: CitationPillSpec[];
}

export function describeCitationCluster(citation: ParsedCitation): CitationClusterSpec {
  return {
    rawText: citation.rawText,
    pills: citation.ranges.map((r) => ({
      label: formatCitationRange(r),
      startMs: r.startMs,
      rangeLabel: r.label,
    })),
  };
}

export interface SummaryCitationBadgesOptions {
  /** Called with the range's start time (ms) when the user clicks the audio glyph. */
  onJumpAudio: (ms: number) => void;
  /** Called with the range's start time (ms) when the user clicks the transcript glyph. */
  onJumpTranscript: (ms: number) => void;
  /**
   * When `false`, the extension emits no decorations at all — the raw
   * `[MM:SS-...]` text in the document falls back to its natural
   * rendering (which the recap editor's `.recap-citation-source` style
   * already hides, so the bracket text stays invisible). The default
   * is `false` so first-time viewers see a clean recap; the user can
   * toggle the pills on from the recap toolbar.
   */
  enabled: boolean;
}

const PLUGIN_KEY = new PluginKey<CitationBadgesPluginState>('summaryCitationBadges');

interface CitationBadgesPluginState {
  enabled: boolean;
  decorations: DecorationSet;
}

/**
 * Audio (speaker / waveform) icon. Inline SVG so the glyph is
 * theme-aware via `currentColor` and we don't drag in an icon library
 * just for two shapes.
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

/** Transcript (stacked lines) icon. */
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
 * Build one labelled pill for a single range. The pill is non-editable
 * (`contenteditable="false"`) so caret navigation skips it. The label
 * is plain text (not a button) so users still understand that the
 * specific time-segment is the unit of interaction; the two icon
 * buttons inside the pill are the actual jump affordances.
 */
function makeRangePillDom(
  spec: CitationPillSpec,
  options: SummaryCitationBadgesOptions
): HTMLElement {
  const pill = document.createElement('span');
  pill.className = 'recap-citation-pill';
  pill.setAttribute('contenteditable', 'false');
  pill.setAttribute('data-recap-range', spec.rangeLabel);

  const label = document.createElement('span');
  label.className = 'recap-citation-pill__label';
  label.textContent = spec.label;
  pill.appendChild(label);

  const actions = document.createElement('span');
  actions.className = 'recap-citation-pill__actions';
  pill.appendChild(actions);

  const audioBtn = document.createElement('button');
  audioBtn.type = 'button';
  audioBtn.className = 'recap-citation-icon recap-citation-icon--audio';
  audioBtn.setAttribute('aria-label', `Jump to audio playback at ${spec.rangeLabel}`);
  audioBtn.title = `Jump to audio playback (${spec.rangeLabel})`;
  audioBtn.innerHTML = audioIconSvg();
  audioBtn.addEventListener('mousedown', (event) => {
    event.preventDefault();
    event.stopPropagation();
  });
  audioBtn.addEventListener('click', (event) => {
    event.preventDefault();
    event.stopPropagation();
    options.onJumpAudio(spec.startMs);
  });

  const transcriptBtn = document.createElement('button');
  transcriptBtn.type = 'button';
  transcriptBtn.className = 'recap-citation-icon recap-citation-icon--transcript';
  transcriptBtn.setAttribute('aria-label', `Jump to transcript at ${spec.rangeLabel}`);
  transcriptBtn.title = `Jump to transcript (${spec.rangeLabel})`;
  transcriptBtn.innerHTML = transcriptIconSvg();
  transcriptBtn.addEventListener('mousedown', (event) => {
    event.preventDefault();
    event.stopPropagation();
  });
  transcriptBtn.addEventListener('click', (event) => {
    event.preventDefault();
    event.stopPropagation();
    options.onJumpTranscript(spec.startMs);
  });

  actions.appendChild(audioBtn);
  actions.appendChild(transcriptBtn);
  return pill;
}

/**
 * Pack every range from one citation into a single widget cluster.
 * Multiple ProseMirror widgets at the same position can shuffle order
 * unpredictably between rebuilds, so we batch them into one container
 * keyed on the citation's raw text.
 */
function makeBadgeCluster(
  cluster: CitationClusterSpec,
  options: SummaryCitationBadgesOptions
): HTMLElement {
  const wrap = document.createElement('span');
  wrap.className = 'recap-citation-cluster';
  wrap.setAttribute('contenteditable', 'false');
  wrap.setAttribute('data-recap-citation', cluster.rawText);
  for (const pill of cluster.pills) wrap.appendChild(makeRangePillDom(pill, options));
  return wrap;
}

/**
 * Build the decoration set for the current document state.
 *
 * For every text node we run the citation parser. For each match we
 * always emit a `Decoration.inline` over the citation range with class
 * `recap-citation-source` — this hides the raw `[...]` text in the
 * editor regardless of whether the pill toggle is on, so the recap
 * stays clean either way. When `enabled` is true we additionally emit
 * a `Decoration.widget` immediately after the hidden range, rendering
 * the cluster of clickable pills.
 *
 * `side: 1` on the widget keeps the cluster on the right of the
 * hidden range even when adjacent text gets edited.
 */
function buildDecorations(
  doc: import('@tiptap/pm/model').Node,
  options: SummaryCitationBadgesOptions,
  enabled: boolean
): DecorationSet {
  const decorations: Decoration[] = [];
  doc.descendants((node, pos) => {
    if (!node.isText || !node.text) return undefined;
    const citations = parseTimestampCitations(node.text);
    if (citations.length === 0) return undefined;
    for (const c of citations) {
      // `pos` is the position **before** the text node; the citation
      // starts at `pos + c.index` and ends at `pos + c.index + c.length`.
      const from = pos + c.index;
      const to = pos + c.index + c.length;
      // 1. Always hide the raw `[...]` text. When the user toggles the
      //    pills off they should see the recap with no timestamps at
      //    all — not raw brackets.
      decorations.push(Decoration.inline(from, to, { class: 'recap-citation-source' }));
      if (enabled) {
        // 2. Pills (only when the user has opted in).
        const cluster = describeCitationCluster(c);
        decorations.push(
          Decoration.widget(to, () => makeBadgeCluster(cluster, options), {
            side: 1,
            key: `cite:${to}:${cluster.rawText}`,
            ignoreSelection: true,
          })
        );
      }
    }
    return undefined;
  });
  return DecorationSet.create(doc, decorations);
}

export const SummaryCitationBadges = Extension.create<SummaryCitationBadgesOptions>({
  name: 'summaryCitationBadges',

  addOptions() {
    return {
      onJumpAudio: () => {},
      onJumpTranscript: () => {},
      enabled: false,
    };
  },

  addProseMirrorPlugins() {
    const options = this.options;
    return [
      new Plugin<CitationBadgesPluginState>({
        key: PLUGIN_KEY,
        state: {
          init(_config, { doc }): CitationBadgesPluginState {
            return {
              enabled: options.enabled,
              decorations: buildDecorations(doc, options, options.enabled),
            };
          },
          apply(tr, prev): CitationBadgesPluginState {
            // Meta channel for live toggling. The recap toolbar
            // dispatches `pushCitationBadgesEnabled(view, enabled)`
            // when the user flips the show/hide switch.
            const meta = tr.getMeta(PLUGIN_KEY) as { enabled?: boolean } | undefined;
            if (meta && typeof meta.enabled === 'boolean') {
              // Keep the extension options in sync so a subsequent
              // doc edit (which rebuilds via the docChanged branch
              // below) still reflects the latest toggle state.
              options.enabled = meta.enabled;
              return {
                enabled: meta.enabled,
                decorations: buildDecorations(tr.doc, options, meta.enabled),
              };
            }
            if (!tr.docChanged) {
              return {
                enabled: prev.enabled,
                decorations: prev.decorations.map(tr.mapping, tr.doc),
              };
            }
            return {
              enabled: prev.enabled,
              decorations: buildDecorations(tr.doc, options, prev.enabled),
            };
          },
        },
        props: {
          decorations(state) {
            return this.getState(state)?.decorations;
          },
          /**
           * Strip `[MM:SS-...]` citations from the **plain text**
           * representation when the user copies a selection. Pills
           * are widget decorations (not in the document) so they're
           * inherently excluded from the clipboard, but the raw
           * bracket text **is** in the document — hidden visually
           * with `display: none` but otherwise live. Without this
           * hook, multi-portion copies would paste the bracket
           * markers into the destination.
           */
          clipboardTextSerializer(slice) {
            const text = slice.content.textBetween(0, slice.content.size, '\n\n', '\n');
            return stripTimestampCitations(text);
          },
          handleDOMEvents: {
            /**
             * Mirror the strip on the **HTML / rich-text** clipboard
             * channel so pastes into rich destinations (Notion,
             * Google Docs, etc.) match the plain-text path. We take
             * over the native copy event, serialize the current slice
             * via the schema's default DOMSerializer, walk the
             * fragment's text nodes to remove citations, and write
             * both `text/plain` and `text/html` ourselves.
             *
             * Returning `false` falls back to default behaviour when
             * the selection is empty or we can't access
             * `clipboardData`.
             */
            copy(view, event) {
              const clip = event.clipboardData;
              if (!clip) return false;
              const sel = view.state.selection;
              if (sel.empty) return false;
              let plainText: string;
              let htmlString: string;
              try {
                const slice = sel.content();
                const rawText = slice.content.textBetween(0, slice.content.size, '\n\n', '\n');
                plainText = stripTimestampCitations(rawText);

                const serializer = DOMSerializer.fromSchema(view.state.schema);
                const tmp = (event.target as HTMLElement)?.ownerDocument
                  ? (event.target as HTMLElement).ownerDocument.createElement('div')
                  : document.createElement('div');
                tmp.appendChild(serializer.serializeFragment(slice.content));
                stripCitationTextFromDom(tmp);
                htmlString = tmp.innerHTML;
              } catch {
                // Any serialization failure → let ProseMirror's
                // default handler run. The text/plain path will
                // still strip via `clipboardTextSerializer` above.
                return false;
              }
              try {
                clip.clearData();
                clip.setData('text/plain', plainText);
                clip.setData('text/html', htmlString);
              } catch {
                return false;
              }
              event.preventDefault();
              return true;
            },
          },
        },
      }),
    ];
  },
});

/**
 * Walk `root` and strip every `[MM:SS-...]` citation from text nodes
 * in place. Used during clipboard HTML serialization. We delete the
 * single space immediately preceding the citation when present so the
 * pasted prose reads naturally (`Plan cutover.` not `Plan cutover .`).
 *
 * Exported for direct unit testing.
 */
export function stripCitationTextFromDom(root: Node): void {
  // Use a stack-based DFS instead of TreeWalker to keep dependencies
  // minimal and avoid jsdom quirks during tests.
  const stack: Node[] = [root];
  while (stack.length) {
    // biome-ignore lint/style/noNonNullAssertion: bounded stack
    const node = stack.pop()!;
    if (node.nodeType === Node.TEXT_NODE) {
      if (typeof node.nodeValue === 'string' && node.nodeValue) {
        node.nodeValue = stripTimestampCitations(node.nodeValue);
      }
      continue;
    }
    for (let i = 0; i < node.childNodes.length; i++) {
      const child = node.childNodes.item(i);
      if (child) stack.push(child);
    }
  }
}

/**
 * Live-toggle the citation pills. Dispatches a meta transaction so the
 * editor rebuilds decorations without losing the document or selection.
 */
export function pushCitationBadgesEnabled(
  view: import('@tiptap/pm/view').EditorView,
  enabled: boolean
): void {
  view.dispatch(view.state.tr.setMeta(PLUGIN_KEY, { enabled }));
}
