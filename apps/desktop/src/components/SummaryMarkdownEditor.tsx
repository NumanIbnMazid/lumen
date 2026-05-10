import { invoke } from '@tauri-apps/api/core';
import Placeholder from '@tiptap/extension-placeholder';
import { Markdown } from '@tiptap/markdown';
import { EditorContent, useEditor } from '@tiptap/react';
import StarterKit from '@tiptap/starter-kit';
import { forwardRef, useEffect, useImperativeHandle, useRef } from 'react';
import { parseSummaryMarkdown, recapSectionHeadingElements } from '../lib/summaryMarkdown.js';

type SummarySection = {
  id: string;
  title: string;
  content: string;
  speakers: string[];
  anchorTimeS?: number | null;
  endTimeS?: number | null;
  transcriptContext?: string | null;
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
  onSynced: (row: SummaryPayload) => void;
};

const SYNC_MS = 600;

export const SummaryMarkdownEditor = forwardRef<SummaryMarkdownEditorHandle, Props>(
  function SummaryMarkdownEditor({ meetingId, summaryId, initialMarkdown, onSynced }, ref) {
    const syncTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
    const lastSent = useRef<string | null>(null);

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
