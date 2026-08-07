import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { Speaker } from '../hooks/useSpeakers.js';
import { useStickySpeakerNumbering } from '../hooks/useStickySpeakerNumbering.js';
import type { VoiceLibraryProfile } from '../hooks/useVoiceLibrary.js';
import {
  type SpeakerAssignTarget,
  applyClusterAssignTarget,
  applyLineAssignTarget,
  findSpeakerNameCollision,
  saveSpeakerDisplayName,
} from '../lib/speakerAssignActions.js';
import {
  speakerChipLabel,
  speakerIsUnidentified,
  speakerNumberingOrder,
} from '../lib/speakerDisplay.js';
import { speakerColor } from '../lib/transcript.js';

export type SpeakerQuickPickerScope = 'line' | 'cluster';

type ClusterProps = {
  scope: 'cluster';
  meetingId: string;
  fromSpeakerId: string;
  anchorRect: DOMRect;
  speakers: Speaker[];
  voiceLibraryProfiles: VoiceLibraryProfile[];
  onClose: () => void;
  onAssigned?: () => void;
};

type LineProps = {
  scope: 'line';
  meetingId: string;
  startMs: number;
  endMs: number;
  currentSpeakerId: string | null;
  anchorRect: DOMRect;
  speakers: Speaker[];
  voiceLibraryProfiles: VoiceLibraryProfile[];
  onClose: () => void;
};

export type SpeakerQuickPickerProps = ClusterProps | LineProps;

type QuickOption = {
  key: string;
  label: string;
  accent?: string | undefined;
  target: SpeakerAssignTarget;
  section: 'meeting' | 'library';
};

function QuickOptionRow({
  label,
  accentColor,
  disabled,
  onClick,
}: {
  label: string;
  accentColor?: string;
  disabled: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      role="menuitem"
      disabled={disabled}
      className="lumen-speaker-quick-option lumen-interactive-hover disabled:opacity-50"
      onClick={onClick}
    >
      <span
        className="lumen-speaker-quick-option-dot"
        style={{ background: accentColor ?? 'var(--lumen-text-muted)' }}
        aria-hidden
      />
      <span className="min-w-0 truncate">{label}</span>
    </button>
  );
}

function OptionSection({
  title,
  options,
  busy,
  onPick,
}: {
  title: string;
  options: QuickOption[];
  busy: boolean;
  onPick: (target: SpeakerAssignTarget) => void;
}) {
  if (options.length === 0) return null;
  return (
    <div className="lumen-speaker-quick-section">
      <p className="lumen-speaker-quick-section-label">{title}</p>
      {options.map((opt) => (
        <QuickOptionRow
          key={opt.key}
          label={opt.label}
          {...(typeof opt.accent === 'string' ? { accentColor: opt.accent } : {})}
          disabled={busy}
          onClick={() => onPick(opt.target)}
        />
      ))}
    </div>
  );
}

/**
 * Single, persistent, coarse live region for correction OUTCOMES only (WCAG
 * 4.1.3) — never per-row/streaming content (W28 P4). `SpeakerQuickPicker`
 * unmounts itself in the same tick a correction succeeds, so this node is
 * deliberately NOT rendered inside the popover's own JSX: if the live region
 * left the DOM together with the content change, assistive tech would have no
 * chance to observe the mutation before it left the accessibility tree.
 * Appended once, directly to `document.body` (the popover's own portal
 * target), and reused across opens rather than recreated each time.
 */
export const SPEAKER_PICKER_ANNOUNCER_ID = 'lumen-speaker-picker-live-region';

/**
 * Exported for direct unit testing. Call ONLY on a completed state
 * transition (a landed correction) — never from render, and never wired to
 * per-row or partial-transcript content.
 */
export function announceSpeakerCorrectionOutcome(message: string): void {
  if (typeof document === 'undefined') return;
  let node = document.getElementById(SPEAKER_PICKER_ANNOUNCER_ID);
  if (!(node instanceof HTMLElement)) {
    node = document.createElement('output');
    node.id = SPEAKER_PICKER_ANNOUNCER_ID;
    node.setAttribute('aria-live', 'polite');
    node.setAttribute('aria-atomic', 'true');
    node.className = 'sr-only';
    document.body.appendChild(node);
  }
  // Clear-then-set: two corrections in a row can land the identical message,
  // and a single write of an unchanged string does not reliably re-announce
  // on every screen reader. Clearing first forces a genuine mutation both times.
  node.textContent = '';
  node.textContent = message;
}

/** Compact picker — type a name or pick from a scrollable list. */
export function SpeakerQuickPicker(props: SpeakerQuickPickerProps) {
  const { scope, meetingId, anchorRect, speakers, voiceLibraryProfiles, onClose } = props;
  const panelRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [draft, setDraft] = useState('');
  // Synchronous in-flight latch: `disabled={busy}` only lands after React commits,
  // so a hard double-click / Enter key-repeat can dispatch a second correction IPC
  // before the disable takes effect — and a doubled line `new_name` correction can
  // create/attach a duplicate speaker for the range (LUM-0101 #1). A ref blocks the
  // re-entry immediately; `finish` clears it on completion.
  const inFlightRef = useRef(false);
  // SC2: a cluster rename whose name matches an EXISTING speaker/profile silently
  // merges the two voice identities server-side. Hold the colliding name here to
  // show a confirm ("merge with existing X?") instead of doing it silently.
  const [mergeConfirm, setMergeConfirm] = useState<string | null>(null);
  // WCAG 2.4.3 — closing previously dumped focus at <body> every time, so a
  // keyboard/screen-reader user lost their place in a long transcript on
  // every correction. Capture whatever had focus at the moment we were
  // triggered — during THIS component's first render, before the layout
  // effect below moves focus into our own input — and hand it back on unmount.
  const triggerRef = useRef<HTMLElement | null>(
    typeof document !== 'undefined' && document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null
  );

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [onClose]);

  // Restore focus on unmount — the ONLY way this popover ever leaves the
  // screen (no internal open/close toggle: the parent stops rendering us on
  // `onClose`). Guarded the same way as `SummaryTemplateManagerModal`'s
  // equivalent restore effect: skip a trigger that's been removed from under
  // us (e.g. a virtualized transcript row scrolled out) rather than focusing
  // a detached node or guessing at a fallback we have no cross-consumer
  // contract for.
  useEffect(() => {
    return () => {
      const trigger = triggerRef.current;
      if (
        trigger?.isConnected &&
        trigger !== document.body &&
        trigger !== document.documentElement
      ) {
        trigger.focus({ preventScroll: true });
      }
    };
  }, []);

  useLayoutEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  useLayoutEffect(() => {
    const panel = panelRef.current;
    if (!panel) return;
    const margin = 10;
    let top = anchorRect.bottom + 4;
    let left = anchorRect.left;
    const pw = panel.offsetWidth;
    const ph = panel.offsetHeight;
    if (left + pw > window.innerWidth - margin) {
      left = Math.max(margin, window.innerWidth - pw - margin);
    }
    if (top + ph > window.innerHeight - margin) {
      top = Math.max(margin, anchorRect.top - ph - 4);
    }
    panel.style.top = `${top}px`;
    panel.style.left = `${left}px`;
  }, [anchorRect]);

  // Sticky: the picker names and colours the same people the rows do.
  const speakerOrder = useStickySpeakerNumbering(
    meetingId,
    useMemo(() => speakerNumberingOrder(speakers), [speakers])
  );
  const excludeSpeakerId = scope === 'cluster' ? props.fromSpeakerId : props.currentSpeakerId;

  const { meetingOptions, libraryOptions } = useMemo(() => {
    const linked = new Set<string>();
    for (const s of speakers) {
      if (s.voice_profile_id) linked.add(s.voice_profile_id);
    }
    const orderIndex = new Map(speakerOrder.map((id, i) => [id, i]));
    const meeting: QuickOption[] = speakers
      .filter((s) => s.id !== excludeSpeakerId)
      .sort(
        (a, b) =>
          (orderIndex.get(a.id) ?? Number.MAX_SAFE_INTEGER) -
          (orderIndex.get(b.id) ?? Number.MAX_SAFE_INTEGER)
      )
      .map((s) => {
        const accentRaw = speakerColor(s.id, speakerOrder).labelStyle.color;
        return {
          key: `sp-${s.id}`,
          // Match speaker strip + transcript lines ("Speaker 3"), not raw S1/S2 labels.
          label: speakerChipLabel(s, speakerOrder),
          accent: typeof accentRaw === 'string' ? accentRaw : undefined,
          target: { kind: 'meeting_speaker' as const, speakerId: s.id },
          section: 'meeting' as const,
        };
      });
    const library: QuickOption[] = voiceLibraryProfiles
      .filter((vp) => !linked.has(vp.id))
      .map((vp) => ({
        key: `vp-${vp.id}`,
        label: vp.name.trim() || 'Unnamed',
        target: { kind: 'voice_profile' as const, voiceProfileId: vp.id },
        section: 'library' as const,
      }));
    return { meetingOptions: meeting, libraryOptions: library };
  }, [speakers, voiceLibraryProfiles, excludeSpeakerId, speakerOrder]);

  const finish = useCallback(
    (ok: boolean) => {
      inFlightRef.current = false;
      setBusy(false);
      if (ok) {
        setDraft('');
        if (props.scope === 'cluster') props.onAssigned?.();
        // WCAG 4.1.3 — errors already surface (the SC2 merge-confirm banner
        // below is `role="alert"`; thrown/IPC failures reach
        // `globalErrorHandlers`'s alertdialog). Success had no signal at all,
        // so a screen-reader user could not tell a landed correction from a
        // no-op. One coarse, state-transition announcement — never per-row
        // (W28 P4).
        announceSpeakerCorrectionOutcome('Speaker corrected.');
        onClose();
      }
    },
    [onClose, props]
  );

  const applyTarget = useCallback(
    async (target: SpeakerAssignTarget) => {
      if (inFlightRef.current) return;
      inFlightRef.current = true;
      setBusy(true);
      const ok =
        scope === 'cluster'
          ? await applyClusterAssignTarget(meetingId, props.fromSpeakerId, target)
          : await applyLineAssignTarget(meetingId, props.startMs, props.endMs, target);
      finish(ok);
    },
    [finish, meetingId, props, scope]
  );

  // Do the actual cluster rename (bypasses the collision check — used after the
  // user confirms a merge, and for the non-colliding happy path).
  const commitClusterRename = useCallback(
    async (trimmed: string) => {
      if (props.scope !== 'cluster' || inFlightRef.current) return;
      inFlightRef.current = true;
      setBusy(true);
      setMergeConfirm(null);
      finish(await saveSpeakerDisplayName(props.fromSpeakerId, trimmed, meetingId));
    },
    [finish, meetingId, props]
  );

  const submitDraft = useCallback(async () => {
    const trimmed = draft.trim();
    if (!trimmed) return;
    if (scope === 'line') {
      if (inFlightRef.current) return;
      inFlightRef.current = true;
      setBusy(true);
      finish(
        await applyLineAssignTarget(meetingId, props.startMs, props.endMs, {
          kind: 'new_name',
          displayName: trimmed,
        })
      );
      return;
    }
    // Cluster rename: if the name already belongs to another speaker/profile, confirm
    // the identity merge before committing instead of silently merging (SC2).
    const collision = findSpeakerNameCollision(
      trimmed,
      props.fromSpeakerId,
      speakers,
      voiceLibraryProfiles
    );
    if (collision) {
      setMergeConfirm(collision);
      return;
    }
    await commitClusterRename(trimmed);
  }, [commitClusterRename, draft, finish, meetingId, props, scope, speakers, voiceLibraryProfiles]);

  if (typeof document === 'undefined') return null;

  const clusterSpeaker =
    scope === 'cluster' ? speakers.find((s) => s.id === props.fromSpeakerId) : undefined;
  const menuLabel =
    scope === 'line'
      ? 'Who spoke this line?'
      : clusterSpeaker && speakerIsUnidentified(clusterSpeaker)
        ? `Who is ${speakerChipLabel(clusterSpeaker, speakerOrder)}?`
        : 'Change speaker for all their lines';
  const placeholder =
    scope === 'line'
      ? 'Type a name…'
      : clusterSpeaker && speakerIsUnidentified(clusterSpeaker)
        ? 'Or type a new name…'
        : 'Rename…';
  const hasOptions = meetingOptions.length > 0 || libraryOptions.length > 0;

  return createPortal(
    <>
      <button
        type="button"
        className="fixed inset-0 z-[200] cursor-default border-0 p-0"
        style={{ background: 'var(--lumen-modal-scrim)' }}
        aria-label="Close"
        onClick={onClose}
      />
      <div
        ref={panelRef}
        role="menu"
        aria-label={menuLabel}
        className="lumen-popover-panel lumen-speaker-quick-picker fixed z-[201] w-[min(16rem,calc(100vw-1rem))] overflow-hidden rounded-xl"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          // Escape must keep bubbling to the document-level listener above
          // (WCAG 2.1.2 — No Keyboard Trap): the panel is portaled but focus
          // lives inside it the whole time (mount-time focus above), so
          // Escape always originates here. Every OTHER key stays scoped to
          // the panel exactly as before.
          if (e.key === 'Escape') return;
          e.stopPropagation();
        }}
      >
        <p className="lumen-speaker-quick-picker-label">{menuLabel}</p>
        <div className="px-2.5 pb-2">
          <input
            ref={inputRef}
            type="text"
            value={draft}
            disabled={busy}
            placeholder={placeholder}
            aria-label={menuLabel}
            className="glass-input glass-input-focus w-full rounded-md px-2.5 py-2 text-sm"
            style={{
              color: 'var(--lumen-text-primary)',
              background: 'var(--lumen-input-fill)',
            }}
            onChange={(e) => {
              setDraft(e.target.value);
              if (mergeConfirm) setMergeConfirm(null);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void submitDraft();
            }}
          />
        </div>

        {mergeConfirm ? (
          <div className="px-2.5 pb-2">
            <div
              className="rounded-lg border px-3 py-2 text-xs leading-relaxed"
              style={{
                borderColor: 'var(--lumen-status-warn-border)',
                backgroundColor: 'var(--lumen-status-warn-bg)',
                color: 'var(--lumen-status-warn-text)',
              }}
              role="alert"
            >
              <p>
                <strong className="font-medium">“{mergeConfirm}”</strong> already exists. Renaming
                links them as the same person — their voice prints merge across sessions.
              </p>
              <div className="mt-2 flex gap-2">
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void commitClusterRename(draft.trim())}
                  className="rounded-md px-2.5 py-1 text-xs font-semibold text-white disabled:opacity-50"
                  style={{
                    background:
                      'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
                  }}
                >
                  Merge with {mergeConfirm}
                </button>
                <button
                  type="button"
                  onClick={() => setMergeConfirm(null)}
                  className="rounded-md border px-2.5 py-1 text-xs font-medium lumen-interactive-hover"
                  style={{
                    borderColor: 'var(--lumen-popover-border)',
                    color: 'var(--lumen-text-primary)',
                  }}
                >
                  Cancel
                </button>
              </div>
            </div>
          </div>
        ) : null}

        {hasOptions ? (
          <fieldset
            className="lumen-speaker-quick-options m-0 min-w-0 border-0 p-0"
            aria-label="Suggested speakers"
          >
            <OptionSection
              // Cluster scope reassigns every line and folds the two speakers
              // together (voice prints included) — say "merge" so the
              // consequence is clear before the click.
              title={scope === 'cluster' ? 'Merge into' : 'In this meeting'}
              options={meetingOptions}
              busy={busy}
              onPick={(t) => void applyTarget(t)}
            />
            <OptionSection
              title="Voice library"
              options={libraryOptions}
              busy={busy}
              onPick={(t) => void applyTarget(t)}
            />
          </fieldset>
        ) : null}

        {scope === 'line' ? (
          <button
            type="button"
            role="menuitem"
            disabled={busy}
            className="lumen-speaker-quick-option lumen-speaker-quick-option--muted lumen-interactive-hover w-full disabled:opacity-50"
            onClick={() => void applyTarget({ kind: 'reset' })}
          >
            Mark unidentified
          </button>
        ) : null}
      </div>
    </>,
    document.body
  );
}

/** @deprecated Use SpeakerQuickPicker — kept as alias for imports. */
export const SpeakerAssignPopover = SpeakerQuickPicker;
export type SpeakerAssignPopoverProps = SpeakerQuickPickerProps;
export type SpeakerAssignScope = SpeakerQuickPickerScope;
