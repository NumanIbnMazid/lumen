import { invoke } from '@tauri-apps/api/core';
import Placeholder from '@tiptap/extension-placeholder';
import { Markdown } from '@tiptap/markdown';
import { EditorContent, useEditor } from '@tiptap/react';
import StarterKit from '@tiptap/starter-kit';
import { forwardRef, useEffect, useImperativeHandle, useRef } from 'react';
import { parseSummaryMarkdown, recapSectionHeadingElements } from '../lib/summaryMarkdown.js';
import {
  SummaryCitationBadges,
  pushCitationBadgesEnabled,
} from '../lib/tiptap/summaryCitationBadges.js';
import {
  type RecapSectionEditMeta,
  SummaryEditMarkers,
  pushSectionsMeta,
} from '../lib/tiptap/summaryEditMarkers.js';

type SummarySection = {
  id: string;
  title: string;
  content: string;
  speakers: string[];
  anchorTimeS?: number | null;
  endTimeS?: number | null;
  transcriptContext?: string | null;
  /** LLM-generated body captured at recap insert time. Drives the
   * "edited" markers in the editor (see brief 0013). */
  originalContent?: string | null;
  /** First-divergence stamp from Rust. Drives the tooltip. */
  manuallyEditedAt?: number | null;
};

export type SummaryPayload = {
  id: string;
  meetingId: string;
  title: string;
  template: string;
  outputLanguage?: string | null;
  detailLevel?: string | null;
  provider: string;
  fallbackNotice?: string | null;
  sections: SummarySection[];
  actionItems: string[];
  keyTimestamps: { label: string; timeS: number }[];
  createdAt: number;
};

export type SummaryMarkdownEditorHandle = {
  getMarkdown: () => string;
  scrollToSectionIndex: (sectionIndex: number, behavior?: ScrollBehavior) => void;
  /** ProseMirror root; use when measuring heading positions from outside. */
  getEditableRoot: () => HTMLElement | null;
};

type Props = {
  meetingId: string;
  summaryId: string;
  /** Initial markdown for this summary (remount when `summaryId` changes). */
  initialMarkdown: string;
  /** Per-section edit metadata for the manual-edit indicators. Refreshed
   * after every sync via `onSynced`. */
  sectionsMeta: RecapSectionEditMeta[];
  /**
   * Audio Playback jump target. Should both seek and start playback,
   * matching `SessionDetail.seek(ms, true)` semantics.
   */
  onJumpAudio: (ms: number) => void;
  /** Transcript (Echo) jump target — scrolls to the matching sentence. */
  onJumpTranscript: (ms: number) => void;
  /**
   * Whether to render the clickable timestamp pills in the editor.
   * Hidden by default; the recap toolbar's eye toggle flips this on.
   * When `false` the raw `[MM:SS-...]` text is still hidden so the
   * recap reads without any timestamp clutter.
   */
  showCitations?: boolean;
  onSynced: (row: SummaryPayload) => void;
};

const SYNC_MS = 600;

export const SummaryMarkdownEditor = forwardRef<SummaryMarkdownEditorHandle, Props>(
  function SummaryMarkdownEditor(
    {
      meetingId,
      summaryId,
      initialMarkdown,
      sectionsMeta,
      onJumpAudio,
      onJumpTranscript,
      showCitations = false,
      onSynced,
    },
    ref
  ) {
    const syncTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
    const lastSent = useRef<string | null>(null);

    // Callbacks are read at click time, so a stable ref keeps the editor
    // from being torn down when the parent passes new function identities.
    const callbacksRef = useRef({ onJumpAudio, onJumpTranscript });
    useEffect(() => {
      callbacksRef.current.onJumpAudio = onJumpAudio;
      callbacksRef.current.onJumpTranscript = onJumpTranscript;
    }, [onJumpAudio, onJumpTranscript]);

    // Snapshot of `sectionsMeta` at the time the editor was created.
    // `useEditor` is keyed to `summaryId`, so this only re-captures when
    // the user switches between summaries; for all interim updates within
    // a summary lifecycle we dispatch a `pushSectionsMeta` meta
    // transaction (see the `useEffect` below). Stashing in a ref keeps
    // the closure stable and avoids a TipTap rebuild on parent re-render.
    const initialSectionsMetaRef = useRef<RecapSectionEditMeta[]>(sectionsMeta);
    initialSectionsMetaRef.current = sectionsMeta;

    // Initial pill visibility captured at editor mount; subsequent
    // toggles are delivered via `pushCitationBadgesEnabled` so the
    // editor doesn't tear down when the user flips the switch.
    const initialShowCitationsRef = useRef<boolean>(showCitations);

    const editor = useEditor(
      {
        extensions: [
          StarterKit.configure({
            heading: { levels: [1, 2, 3] },
            link: { openOnClick: false },
          }),
          Markdown,
          Placeholder.configure({
            placeholder:
              'Write in Markdown — one page. Use # for the title, ## for sections. **bold**, lists, `code`.',
          }),
          SummaryCitationBadges.configure({
            onJumpAudio: (ms) => callbacksRef.current.onJumpAudio(ms),
            onJumpTranscript: (ms) => callbacksRef.current.onJumpTranscript(ms),
            enabled: initialShowCitationsRef.current,
          }),
          SummaryEditMarkers.configure({ sections: initialSectionsMetaRef.current }),
        ],
        content: initialMarkdown,
        contentType: 'markdown',
        immediatelyRender: false,
        editorProps: {
          attributes: {
            class: 'recap-md-editor-inner',
            spellcheck: 'true',
          },
        },
        onCreate: ({ editor: ed }) => {
          try {
            lastSent.current = ed.getMarkdown().trimEnd();
          } catch {
            lastSent.current = initialMarkdown.trimEnd();
          }
        },
        onUpdate: ({ editor: ed }) => {
          let md: string;
          try {
            md = ed.getMarkdown();
          } catch {
            return;
          }
          const normalized = md.trimEnd();
          if (syncTimer.current) clearTimeout(syncTimer.current);
          syncTimer.current = setTimeout(async () => {
            if (lastSent.current === normalized) return;
            const parsed = parseSummaryMarkdown(md);
            try {
              const row = await invoke<SummaryPayload>('sync_summary_document', {
                meeting_id: meetingId,
                meetingId,
                summary_id: summaryId,
                summaryId,
                title: parsed.title,
                sections: parsed.sections,
                action_items: parsed.actionItems,
                actionItems: parsed.actionItems,
              });
              lastSent.current = normalized;
              onSynced(row);
            } catch {
              /* keep editing; retry on next keystroke batch */
            }
          }, SYNC_MS);
        },
      },
      [summaryId]
    );

    useEffect(() => {
      return () => {
        if (syncTimer.current) clearTimeout(syncTimer.current);
      };
    }, []);

    // Refresh per-section edit metadata in-place. The TipTap doc is not
    // remounted — we just dispatch a plugin-state meta transaction so
    // the decorations rebuild against the new originals / stamps.
    useEffect(() => {
      if (!editor) return;
      pushSectionsMeta(editor.view, sectionsMeta);
    }, [editor, sectionsMeta]);

    // Live-toggle pill visibility without tearing down the editor.
    useEffect(() => {
      if (!editor) return;
      pushCitationBadgesEnabled(editor.view, showCitations);
    }, [editor, showCitations]);

    useImperativeHandle(
      ref,
      () => ({
        getMarkdown: () => {
          if (!editor) return '';
          try {
            return editor.getMarkdown();
          } catch {
            return '';
          }
        },
        scrollToSectionIndex: (sectionIndex: number, behavior?: ScrollBehavior) => {
          if (!editor) return;
          const root = editor.view.dom as HTMLElement | null;
          const heads = recapSectionHeadingElements(root);
          const el = heads[sectionIndex];
          el?.scrollIntoView({ behavior: behavior ?? 'smooth', block: 'start' });
        },
        getEditableRoot: () => {
          if (!editor) return null;
          return editor.view.dom as HTMLElement | null;
        },
      }),
      [editor]
    );

    if (!editor) return null;

    return (
      <div
        className="recap-md-editor glass rounded-2xl border px-5 py-4 min-h-[55vh]"
        style={{ borderColor: 'var(--lumen-glass-border)' }}
      >
        <EditorContent editor={editor} />
      </div>
    );
  }
);
