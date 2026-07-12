/**
 * TipTap extension that marks recap lines (paragraphs / list items) that
 * have been edited away from the LLM-generated original.
 *
 * Per-line detection happens at the **block** level (paragraph, list item,
 * heading) rather than the inline text level — that's the smallest unit the
 * user can hover. We compare each block's trimmed text content against the
 * set of trimmed original lines from `summaryEditDetection.detectEditedLines`.
 *
 * "Edited at" time is per-section (the Rust `summary_section.manually_edited_at`),
 * which we accept here as a single timestamp. Block-level granularity inside
 * a section would be brittle under edit churn (lines move around, get split,
 * etc.) and the section-level time gives the user the most useful signal:
 * "this section was first modified at HH:MM".
 *
 * The extension is configured with an array of section descriptors. It scans
 * the doc by `## …` headings (and `### …` headings when the recap uses the
 * grouped layout) to find where each section's body starts/ends, then
 * compares only blocks inside that range against that section's
 * `originalContent`.
 */

import type { Node as PmNode } from '@tiptap/pm/model';
import { Plugin, PluginKey } from '@tiptap/pm/state';
import { Decoration, DecorationSet } from '@tiptap/pm/view';
// `@tiptap/react` re-exports `Extension` from `@tiptap/core` (`export * from '@tiptap/core'`),
// so we centralise TipTap imports on the React package.
import { Extension } from '@tiptap/react';
import { formatRelativeEditedAt } from '../summaryEditDetection.js';

export interface RecapSectionEditMeta {
  /** `## Topics` heading text (or `### Topic` when grouped). Match is case + whitespace exact. */
  title: string;
  /** LLM original body Markdown captured at recap insert time. */
  originalContent: string | null;
  /** Rust `manually_edited_at` (epoch ms) — drives the tooltip. */
  manuallyEditedAt: number | null;
}

export interface SummaryEditMarkersOptions {
  /** Refreshed whenever the summary row changes. The extension is keyed
   * by `summaryId` so swapping summaries also rebuilds decorations. */
  sections: RecapSectionEditMeta[];
}

const PLUGIN_KEY = new PluginKey<DecorationSet>('summaryEditMarkers');

/**
 * Trim + strip leading list-marker noise so a current `<li>` whose text
 * is `Item one` lines up with an original line that was `- Item one`.
 * We trim *both* sides identically before comparing — the comparison is
 * exact on the remaining text.
 *
 * Exported for regression coverage: this canonicalisation is the sole bridge
 * between block text and original Markdown, so a change here silently flips
 * which recap lines render as edited.
 */
export function normaliseBlockText(text: string): string {
  return text
    .replace(/^\s+/, '')
    .replace(/^[-*]\s+/, '')
    .replace(/^\d+\.\s+/, '')
    .replace(/^\[[ xX]\]\s+/, '')
    .replace(/\s+$/, '');
}

/**
 * Canonical set of a section's original Markdown lines, marker-stripped so
 * they compare equal to the block text of the rendered `<li>`/`<p>` nodes
 * (which carries no `- ` / `1. ` prefix). We split on `\n` here rather than
 * reusing `detectEditedLines` because detection deliberately does NOT strip
 * list markers — the two callers need different canonical forms.
 *
 * Exported for regression coverage.
 */
export function originalLineSet(content: string | null): Set<string> {
  if (!content) return new Set();
  return new Set(
    content
      .replace(/\r\n/g, '\n')
      .split('\n')
      .map((l) => normaliseBlockText(l))
      .filter((l) => l.length > 0)
  );
}

/**
 * Locate the document position ranges occupied by each section's body so
 * we can scope edit detection per-section.
 *
 * Strategy: walk the top-level children of the doc, keep an "active
 * section" pointer at each heading whose text matches one of our
 * sections (matched in `sections` order; once consumed it does not match
 * again). Blocks while a section is active belong to that section.
 */
function findSectionRanges(
  doc: PmNode,
  sections: RecapSectionEditMeta[]
): Map<number, { from: number; to: number }> {
  // index in `sections` → ProseMirror range that holds its body
  const out = new Map<number, { from: number; to: number }>();
  if (sections.length === 0) return out;

  let activeIdx = -1;
  let activeFrom = -1;
  let nextIdx = 0;

  doc.descendants((node, pos) => {
    if (node.type.name === 'heading') {
      const level = node.attrs.level as number | undefined;
      if (level === 2 || level === 3) {
        // Close the previous section's range up to here.
        if (activeIdx >= 0 && activeFrom >= 0) {
          out.set(activeIdx, { from: activeFrom, to: pos });
        }
        activeIdx = -1;
        activeFrom = -1;
        // Try to match this heading against the next pending section.
        const text = node.textContent.trim();
        if (nextIdx < sections.length) {
          const target = sections[nextIdx];
          if (target && target.title.trim() === text) {
            activeIdx = nextIdx;
            activeFrom = pos + node.nodeSize;
            nextIdx += 1;
          }
        }
      }
      return false; // don't descend into the heading's children
    }
    return undefined;
  });

  if (activeIdx >= 0 && activeFrom >= 0) {
    out.set(activeIdx, { from: activeFrom, to: doc.content.size });
  }
  return out;
}

function buildDecorations(doc: PmNode, sections: RecapSectionEditMeta[]): DecorationSet {
  if (sections.length === 0) {
    return DecorationSet.empty;
  }
  const ranges = findSectionRanges(doc, sections);
  if (ranges.size === 0) return DecorationSet.empty;

  const decos: Decoration[] = [];
  for (const [idx, range] of ranges.entries()) {
    const meta = sections[idx];
    if (!meta) continue;
    // No edit signal worth showing — skip the whole section.
    if (meta.manuallyEditedAt == null && (meta.originalContent ?? '').length > 0) {
      continue;
    }
    const originals = originalLineSet(meta.originalContent ?? null);
    const tooltip = formatRelativeEditedAt(meta.manuallyEditedAt) || 'Edited';

    doc.nodesBetween(range.from, range.to, (node, pos) => {
      if (!node.isBlock) return undefined;
      // Only mark "leaf-ish" blocks the user perceives as lines.
      if (node.type.name === 'paragraph' || node.type.name === 'listItem') {
        const text = normaliseBlockText(node.textContent);
        if (!text) return undefined;
        // When there's no LLM baseline at all, every non-empty line is edited.
        const isEdited = meta.originalContent == null ? true : !originals.has(text);
        if (isEdited) {
          decos.push(
            Decoration.node(pos, pos + node.nodeSize, {
              class: 'recap-line-edited',
              title: tooltip,
              'data-edited-tooltip': tooltip,
            })
          );
        }
      }
      // Continue walking — list items can contain paragraphs we still
      // want to mark individually if the user typed multiple lines into
      // one bullet.
      return undefined;
    });
  }
  return DecorationSet.create(doc, decos);
}

export const SummaryEditMarkers = Extension.create<SummaryEditMarkersOptions>({
  name: 'summaryEditMarkers',

  addOptions() {
    return { sections: [] };
  },

  addProseMirrorPlugins() {
    const self = this;
    return [
      new Plugin<DecorationSet>({
        key: PLUGIN_KEY,
        state: {
          init(_config, { doc }) {
            return buildDecorations(doc, self.options.sections);
          },
          apply(tr, oldSet) {
            const next = tr.getMeta(PLUGIN_KEY) as { sections: RecapSectionEditMeta[] } | undefined;
            if (next) {
              self.options.sections = next.sections;
              return buildDecorations(tr.doc, next.sections);
            }
            if (!tr.docChanged) return oldSet.map(tr.mapping, tr.doc);
            return buildDecorations(tr.doc, self.options.sections);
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

/**
 * Helper to push refreshed section metadata into a live editor without
 * tearing it down. The TipTap editor exposes its `view`; consumers call
 * `pushSectionsMeta(editorView, sections)` after every sync.
 */
export function pushSectionsMeta(
  view: import('@tiptap/pm/view').EditorView,
  sections: RecapSectionEditMeta[]
): void {
  view.dispatch(view.state.tr.setMeta(PLUGIN_KEY, { sections }));
}
