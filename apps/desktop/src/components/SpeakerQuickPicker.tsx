import { invoke } from '@tauri-apps/api/core';
import {
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { createPortal } from 'react-dom';
import { type Speaker, speakerIsProvisional } from '../hooks/useSpeakers.js';
import { useStickySpeakerNumbering } from '../hooks/useStickySpeakerNumbering.js';
import type { VoiceLibraryProfile } from '../hooks/useVoiceLibrary.js';
import {
  type LineAssignOwnerRestriction,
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
  /**
   * How many rows `[startMs, endMs)` covers **as the reader sees them**,
   * counted by the surface that opened this picker. One when opened from a
   * line; the block's length when opened from a paragraph header.
   *
   * It has to be counted up there. This component can reach a segment count,
   * but the grouper folds several segments into one visible row, so that
   * number contradicts the transcript — and copy whose number the screen
   * disagrees with is worse than copy with no number at all.
   */
  lineCount?: number;
  /**
   * Restrict the span to its current owner, including a null owner. Even a
   * single line can overlap another voice. See `LineAssignOwnerRestriction`.
   */
  restrictToOwner?: boolean;
  /**
   * Start with "Apply to every line" ticked. The transcript sets it when the
   * line's speaker is a numbered voice with no name yet: naming "Speaker 3"
   * almost always means all of their lines (LUM-0302). Picking an existing
   * person still asks before it moves them all.
   */
  initialApplyToWholeSpeaker?: boolean;
};

export type SpeakerQuickPickerProps = ClusterProps | LineProps;

type QuickOption = {
  key: string;
  label: string;
  accent?: string | undefined;
  target: SpeakerAssignTarget;
  section: 'meeting' | 'library' | 'invite';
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
  onPick: (target: SpeakerAssignTarget, label: string) => void;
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
          onClick={() => onPick(opt.target, opt.label)}
        />
      ))}
    </div>
  );
}

/**
 * The one confirmation shape this popover has. Both things worth stopping for —
 * an identity merge (SC2) and a change that rewrites every line of a speaker —
 * ask in the same banner, with the same `role="alert"`, so a reader learns the
 * pattern once. Only ever ONE is on screen at a time — `mergeConfirm` and
 * `bulkConfirm` are rendered as a single either/or below, and each setter
 * clears the other.
 */
function ConfirmBanner({
  busy,
  confirmLabel,
  onConfirm,
  onCancel,
  children,
}: {
  busy: boolean;
  confirmLabel: string;
  onConfirm: () => void;
  onCancel: () => void;
  children: ReactNode;
}) {
  return (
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
        {children}
        <div className="mt-2 flex gap-2">
          <button
            type="button"
            disabled={busy}
            onClick={onConfirm}
            className="rounded-md px-2.5 py-1 text-xs font-semibold text-white disabled:opacity-50"
            style={{
              background:
                'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
            }}
          >
            {confirmLabel}
          </button>
          <button
            type="button"
            onClick={onCancel}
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
  // RC6 #2: the reassignment a reader asked to apply to EVERY line of a speaker,
  // held until they confirm it. One mis-tick of the checkbox below otherwise
  // rewrote every row that speaker is on, with no undo and no warning.
  const [bulkConfirm, setBulkConfirm] = useState<{
    target: SpeakerAssignTarget;
    label: string;
  } | null>(null);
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
      // Only when focus went down with the panel. If it has already moved on —
      // into the picker that replaces this one when another line is chosen, or
      // to a control the reader tabbed to — pulling it back would strand it
      // outside the open picker (LUM-0302 review).
      const active = document.activeElement;
      const focusWasLost =
        active === null || active === document.body || active === document.documentElement;
      if (
        focusWasLost &&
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

  /**
   * The speaker whose every line this correction should move, or `null` for the
   * one line under the cursor.
   *
   * Only meaningful in line scope: cluster scope already moves everything.
   *
   * **Why a row showing no name usually still gets this control (RC6 #1).** A
   * row reads `Unknown speaker` for three different reasons — the three
   * `SpeakerIdentityGap` cases in `speakerDisplay.ts` — and only ONE of them is
   * a missing cluster:
   *
   * - `unpromoted` — a cluster exists, the promotion gate has not cleared it.
   * - `unnumbered` — a cluster exists, the backend speaker projection has not
   *   arrived, so no `Speaker N` slot is reserved and it is absent from
   *   `speakers` here (the label below falls back to "this speaker").
   * - `unattributed` — `sentence.speakerId` is genuinely `null`: the engine
   *   attributed these words to no voice at all.
   *
   * The first two carry a real cluster id, which is exactly the `fromSpeakerId`
   * `applyClusterAssignTarget` needs, so the bulk action IS offered there — the
   * unnamed rows are the ones a reader most wants it on. The third cannot work
   * and is not a matter of wording: `speaker_merge` / `speaker_assign_voice`
   * are keyed on a source speaker, and a row with no speaker has no set of rows
   * to generalise to and no id to send. Bulk-assigning "every line the engine
   * attributed to nobody" would be a different backend capability (a
   * range-free `speaker_correct_lines`), and none exists — so the control stays
   * hidden there rather than being offered and failing.
   */
  const [applyToWholeSpeaker, setApplyToWholeSpeaker] = useState(
    props.scope === 'line' && props.initialApplyToWholeSpeaker === true
  );
  const wholeSpeakerAvailable = scope === 'line' && props.currentSpeakerId !== null;
  // How many visible rows this correction moves before the bulk box widens it.
  const lineCount = props.scope === 'line' ? Math.max(1, props.lineCount ?? 1) : 1;
  /**
   * Which rows in the span may move. Computed once because there are two ways
   * out of this picker — picking an option and typing a name — and a guard
   * that only one of them applies is not a guard.
   *
   * Transcript corrections name the selected owner because both a block and
   * a single line can overlap another speaker's row.
   */
  const ownerRestriction: LineAssignOwnerRestriction | undefined =
    props.scope === 'line' && props.restrictToOwner
      ? { currentOwnerId: props.currentSpeakerId }
      : undefined;
  const currentSpeakerLabel = useMemo(() => {
    if (!wholeSpeakerAvailable || props.scope !== 'line') return '';
    const current = speakers.find((s) => s.id === props.currentSpeakerId);
    return current ? speakerChipLabel(current, speakerOrder) : 'this speaker';
  }, [props, speakerOrder, speakers, wholeSpeakerAvailable]);
  const everyLine =
    wholeSpeakerAvailable && applyToWholeSpeaker && props.scope === 'line'
      ? props.currentSpeakerId
      : null;
  /**
   * The speaker "every line" would rename is a numbered voice nobody has named
   * yet ("Speaker 3") — the same test the transcript uses to tick the box for
   * them by default, so a provisional "Unknown speaker" is not included.
   */
  const everyLineSpeakerUnnamed = useMemo(() => {
    const speaker = everyLine === null ? undefined : speakers.find((s) => s.id === everyLine);
    return (
      speaker !== undefined && speakerIsUnidentified(speaker) && !speakerIsProvisional(speaker)
    );
  }, [everyLine, speakers]);

  /**
   * Names from the calendar invite (LUM-0261).
   *
   * This is the roster reaching the person doing the naming: "which of these
   * four?" instead of a blank field. It deliberately does **not** touch
   * acoustic matching — that is a change to logic with forty tickets of tuning
   * behind it and has to be measured, not assumed.
   *
   * They route through the existing `new_name` target, the same one the
   * free-text box uses, so there is no new assignment path to get wrong.
   */
  const [inviteNames, setInviteNames] = useState<string[]>([]);
  useEffect(() => {
    let cancelled = false;
    if (!meetingId) {
      setInviteNames([]);
      return;
    }
    void invoke<string[]>('meeting_attendees', { meetingId })
      .then((names) => {
        if (!cancelled) setInviteNames(names ?? []);
      })
      .catch(() => {
        // No calendar, or an older meeting. The picker simply offers one fewer
        // section; it must never fail to open because of this.
      });
    return () => {
      cancelled = true;
    };
  }, [meetingId]);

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
    // A library profile named like a speaker already in this meeting is offered
    // by that speaker above; listing it again made one person look like two
    // choices (LUM-0302).
    const meetingNames = new Set(
      speakers
        .map((s) => s.name?.trim().toLowerCase())
        .filter((name): name is string => Boolean(name))
    );
    const library: QuickOption[] = voiceLibraryProfiles
      .filter((vp) => !linked.has(vp.id) && !meetingNames.has(vp.name.trim().toLowerCase()))
      .map((vp) => ({
        key: `vp-${vp.id}`,
        label: vp.name.trim() || 'Unnamed',
        target: { kind: 'voice_profile' as const, voiceProfileId: vp.id },
        section: 'library' as const,
      }));
    return { meetingOptions: meeting, libraryOptions: library };
  }, [speakers, voiceLibraryProfiles, excludeSpeakerId, speakerOrder]);

  const inviteOptions: QuickOption[] = useMemo(() => {
    // A name already on a speaker here, or already in the library, is offered
    // by the sections above. Repeating it would make the same person look like
    // two different choices.
    const taken = new Set(
      [
        ...speakers.map((s) => s.name?.trim().toLowerCase()),
        ...voiceLibraryProfiles.map((vp) => vp.name?.trim().toLowerCase()),
      ].filter(Boolean) as string[]
    );
    return inviteNames
      .map((n) => n.trim())
      .filter((n) => n.length > 0 && !taken.has(n.toLowerCase()))
      .map((name) => ({
        key: `inv-${name}`,
        label: name,
        target: { kind: 'new_name' as const, displayName: name },
        section: 'invite' as const,
      }));
  }, [inviteNames, speakers, voiceLibraryProfiles]);

  const finish = useCallback(
    (ok: boolean, movedEveryLine: boolean) => {
      inFlightRef.current = false;
      setBusy(false);
      if (ok) {
        setDraft('');
        if (props.scope === 'cluster') props.onAssigned?.();
        // WCAG 4.1.3 — errors already surface (the confirm banners below are
        // `role="alert"`; thrown/IPC failures reach `globalErrorHandlers`'s
        // alertdialog). Success had no signal at all, so a screen-reader user
        // could not tell a landed correction from a no-op. One coarse,
        // state-transition announcement — never per-row (W28 P4).
        //
        // RC6 #3: a change that rewrote every line of a speaker used to
        // announce the same three words as a one-line fix, so the two biggest
        // possible outcomes of this popover were indistinguishable without
        // sight of the transcript. `movedEveryLine` is what was actually
        // dispatched, not what the checkbox says — a "mark unidentified" while
        // the box is ticked still only touches this line, and must not claim
        // otherwise.
        announceSpeakerCorrectionOutcome(
          movedEveryLine
            ? `Speaker corrected on every line from ${currentSpeakerLabel}.`
            : // Opened from a block header, one click moves several rows. A
              // screen-reader user has no other way to tell that from a
              // one-line fix, which is the same reason `movedEveryLine` exists.
              lineCount > 1
              ? `Speaker corrected on ${lineCount} lines.`
              : 'Speaker corrected.'
        );
        onClose();
      }
    },
    [currentSpeakerLabel, lineCount, onClose, props]
  );

  const applyTarget = useCallback(
    async (target: SpeakerAssignTarget) => {
      if (inFlightRef.current) return;
      inFlightRef.current = true;
      setBusy(true);
      setBulkConfirm(null);
      let ok: boolean;
      let movedEveryLine = false;
      if (scope === 'cluster') {
        ok = await applyClusterAssignTarget(meetingId, props.fromSpeakerId, target);
      } else if (everyLine !== null && target.kind === 'new_name') {
        // Naming every line of somebody IS renaming them, and
        // `applyClusterAssignTarget` has no `new_name` case — routing it there
        // returns false and silently does nothing. This arm exists so the
        // typed-name half of the bulk control reaches the same confirmation and
        // the same backend call as the option-picking half; independent review
        // found it committing a whole-speaker rename with no confirmation at
        // all. The SC2 collision gate still runs first, in `submitDraft`.
        movedEveryLine = true;
        ok = await saveSpeakerDisplayName(everyLine, target.displayName, meetingId);
      } else if (everyLine !== null && target.kind !== 'reset') {
        // Same backend call the speaker panel's merge uses. Correcting one line
        // at a time was the only thing this picker could do, so a speaker the
        // engine split or mislabelled had to be fixed row by row down the whole
        // meeting (owner report, 2026-08-12).
        movedEveryLine = true;
        ok = await applyClusterAssignTarget(meetingId, everyLine, target);
      } else {
        // `reset` lands here even with the bulk box ticked, deliberately:
        // `applyClusterAssignTarget` has no `reset` case and returns false for
        // one, so the bulk route turned "Mark unidentified" into a silent
        // no-op — no change, no error, picker still open. There is no backend
        // bulk-unidentify to call instead, so the action stays honest about
        // its reach and the button below renames itself to match.
        ok = await applyLineAssignTarget(
          meetingId,
          props.startMs,
          props.endMs,
          target,
          ownerRestriction
        );
      }
      finish(ok, movedEveryLine);
    },
    [everyLine, finish, meetingId, ownerRestriction, props, scope]
  );

  /**
   * Gate between picking an option and dispatching it.
   *
   * A one-line correction is cheap to undo by hand, so it still goes straight
   * through. A bulk reassignment can rewrite dozens of rows and there is no
   * undo anywhere in this flow, so it asks first (RC6 #2).
   */
  const requestTarget = useCallback(
    (target: SpeakerAssignTarget, label: string) => {
      if (everyLine === null) {
        void applyTarget(target);
        return;
      }
      // One banner at a time — see `ConfirmBanner`.
      setMergeConfirm(null);
      setBulkConfirm({ target, label });
    },
    [applyTarget, everyLine]
  );

  /**
   * The speaker a typed name would rename outright, or `null` when the name
   * applies to one line only.
   *
   * Cluster scope always renames its speaker. Line scope does too once "apply
   * to every line" is ticked, because naming all of somebody's lines IS naming
   * them — and that means it must pass the same collision gate, which it did
   * not when this control was added.
   */
  const renameTargetId = scope === 'cluster' ? props.fromSpeakerId : everyLine;

  // Do the actual rename (bypasses the collision check — used after the
  // user confirms a merge, and for the non-colliding happy path).
  const commitClusterRename = useCallback(
    async (trimmed: string) => {
      if (renameTargetId === null || inFlightRef.current) return;
      inFlightRef.current = true;
      setBusy(true);
      setMergeConfirm(null);
      setBulkConfirm(null);
      // In line scope a rename is only ever reached with "apply to every line"
      // ticked (`renameTargetId` is `everyLine` there), so it changed every row
      // of this speaker and must announce that.
      finish(await saveSpeakerDisplayName(renameTargetId, trimmed, meetingId), scope === 'line');
    },
    [finish, meetingId, renameTargetId, scope]
  );

  const submitDraft = useCallback(async () => {
    const trimmed = draft.trim();
    if (!trimmed) return;
    if (scope === 'line' && renameTargetId === null) {
      if (inFlightRef.current) return;
      inFlightRef.current = true;
      setBusy(true);
      finish(
        await applyLineAssignTarget(
          meetingId,
          props.startMs,
          props.endMs,
          { kind: 'new_name', displayName: trimmed },
          ownerRestriction
        ),
        false
      );
      return;
    }
    if (renameTargetId === null) return;
    // Rename: if the name already belongs to another speaker/profile, confirm
    // the identity merge before committing instead of silently merging (SC2).
    // Reached from cluster scope, and from a line correction the reader has
    // asked to apply to every line of this speaker — `speaker_rename` resolves
    // the name through `upsert_voice_profile_by_name`, which merges two voice
    // identities across the whole library, so the gate cannot depend on which
    // control opened the picker.
    const collision = findSpeakerNameCollision(
      trimmed,
      renameTargetId,
      speakers,
      voiceLibraryProfiles
    );
    if (collision) {
      setMergeConfirm(collision);
      return;
    }
    // A typed name in cluster scope renames the speaker the reader deliberately
    // opened. The same name typed on a LINE with "apply to every line" ticked
    // rewrites every row that speaker is on, from a control that looks like a
    // one-line correction — so it goes through the same confirmation the
    // option-picking half already raises. Except for a speaker nobody has named
    // yet (LUM-0306, the owner's decision): giving "Speaker 3" a new name on
    // every line is what the box, ticked for them by default, is for, and
    // their chip does it in one step too. The change is still announced.
    if (everyLine !== null) {
      if (everyLineSpeakerUnnamed) {
        await applyTarget({ kind: 'new_name', displayName: trimmed });
        return;
      }
      requestTarget({ kind: 'new_name', displayName: trimmed }, trimmed);
      return;
    }
    await commitClusterRename(trimmed);
  }, [
    applyTarget,
    commitClusterRename,
    draft,
    everyLine,
    everyLineSpeakerUnnamed,
    finish,
    meetingId,
    ownerRestriction,
    props,
    renameTargetId,
    requestTarget,
    scope,
    speakers,
    voiceLibraryProfiles,
  ]);

  if (typeof document === 'undefined') return null;

  const clusterSpeaker =
    scope === 'cluster' ? speakers.find((s) => s.id === props.fromSpeakerId) : undefined;
  const menuLabel =
    scope === 'line'
      ? lineCount > 1
        ? `Who spoke these ${lineCount} lines?`
        : 'Who spoke this line?'
      : clusterSpeaker && speakerIsUnidentified(clusterSpeaker)
        ? `Who is ${speakerChipLabel(clusterSpeaker, speakerOrder)}?`
        : 'Change speaker for all their lines';
  const placeholder =
    scope === 'line'
      ? 'Type a name…'
      : clusterSpeaker && speakerIsUnidentified(clusterSpeaker)
        ? 'Or type a new name…'
        : 'Rename…';
  const hasOptions =
    meetingOptions.length > 0 || libraryOptions.length > 0 || inviteOptions.length > 0;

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
        <div className="flex items-center gap-1.5 px-2.5 pb-2">
          <input
            ref={inputRef}
            type="text"
            value={draft}
            disabled={busy}
            placeholder={placeholder}
            aria-label={menuLabel}
            className="glass-input glass-input-focus min-w-0 flex-1 rounded-md px-2.5 py-2 text-sm"
            style={{
              color: 'var(--lumen-text-primary)',
              background: 'var(--lumen-input-fill)',
            }}
            onChange={(e) => {
              setDraft(e.target.value);
              // Typing is a different answer to the same question, so neither
              // pending confirmation is still the reader's intent.
              if (mergeConfirm) setMergeConfirm(null);
              if (bulkConfirm) setBulkConfirm(null);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void submitDraft();
            }}
          />
          {/* Enter was the only way to keep a typed name, and nothing on screen
              said so (LUM-0302). The button does exactly what Enter does. */}
          {draft.trim() ? (
            <button
              type="button"
              disabled={busy}
              aria-label="Save name"
              onClick={() => void submitDraft()}
              className="shrink-0 rounded-md px-2.5 py-2 text-xs font-semibold disabled:opacity-50"
              style={{
                color: 'var(--lumen-on-accent-text)',
                background:
                  'linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%, var(--lumen-accent-to))',
              }}
            >
              Save
            </button>
          ) : null}
        </div>

        {wholeSpeakerAvailable ? (
          <div className="px-2.5 pb-2">
            <label className="flex cursor-pointer items-center gap-2 text-xs leading-snug">
              <input
                type="checkbox"
                checked={applyToWholeSpeaker}
                disabled={busy}
                onChange={(e) => {
                  // Both banners were raised for the reach this checkbox
                  // defines. Toggling it changes `renameTargetId` underneath
                  // them, and a merge confirm left standing after an untick
                  // commits nothing at all when clicked. Ask again instead.
                  setMergeConfirm(null);
                  setBulkConfirm(null);
                  setApplyToWholeSpeaker(e.target.checked);
                }}
              />
              <span style={{ color: 'var(--lumen-text-secondary)' }}>
                Apply to every line from {currentSpeakerLabel}
              </span>
            </label>
          </div>
        ) : null}

        {/*
          Exactly one confirmation can be on screen. The merge gate wins when
          both could apply: it guards the wider consequence (two voice identities
          folded together across the whole library, not just this meeting's
          lines), and it is the one the reader's own typing just raised.
        */}
        {mergeConfirm ? (
          <ConfirmBanner
            busy={busy}
            confirmLabel={`Merge with ${mergeConfirm}`}
            onConfirm={() => void commitClusterRename(draft.trim())}
            onCancel={() => setMergeConfirm(null)}
          >
            <p>
              <strong className="font-medium">“{mergeConfirm}”</strong> already exists. Renaming
              links them as the same person — their voice prints merge across sessions.
              {everyLine !== null ? ' Every line they are on in this meeting changes too.' : ''}
            </p>
          </ConfirmBanner>
        ) : bulkConfirm ? (
          <ConfirmBanner
            busy={busy}
            confirmLabel="Move every line"
            onConfirm={() => void applyTarget(bulkConfirm.target)}
            onCancel={() => setBulkConfirm(null)}
          >
            {/*
              No line count in this sentence, deliberately. The picker is handed
              one line's range plus the meeting's speaker list; the set of rows a
              reader sees is projected in `LiveTranscript` (grouping →
              `coalesceTrailingProvisionalTurn` → continuation marking) and never
              reaches here. The shared transcript store's raw segment count is
              reachable but is a DIFFERENT number from the rows on screen — the
              grouper folds several segments into one row — and a confirmation
              whose number the transcript contradicts is worse than one with no
              number. Stating a real count needs that row projection passed in
              from the transcript surface.
            */}
            <p>
              This changes{' '}
              <strong className="font-medium">every line from {currentSpeakerLabel}</strong> in this
              meeting to {bulkConfirm.label}, not just this one. There is no undo.
            </p>
          </ConfirmBanner>
        ) : null}

        {hasOptions ? (
          // The list scrolls in a div: a fieldset does not clip its own overflow,
          // so the last names were drawn under "Mark unidentified" (LUM-0302).
          <div className="lumen-speaker-quick-options">
            <fieldset className="m-0 min-w-0 border-0 p-0" aria-label="Suggested speakers">
              <OptionSection
                // Cluster scope reassigns every line and folds the two speakers
                // together (voice prints included) — say "merge" so the
                // consequence is clear before the click.
                title={scope === 'cluster' ? 'Merge into' : 'In this meeting'}
                options={meetingOptions}
                busy={busy}
                onPick={requestTarget}
              />
              <OptionSection
                title="Voice library"
                options={libraryOptions}
                busy={busy}
                onPick={requestTarget}
              />
              <OptionSection
                title="From the invite"
                options={inviteOptions}
                busy={busy}
                onPick={requestTarget}
              />
            </fieldset>
          </div>
        ) : null}

        {scope === 'line' ? (
          <button
            type="button"
            role="menuitem"
            disabled={busy}
            className="lumen-speaker-quick-option lumen-speaker-quick-option--muted lumen-interactive-hover w-full disabled:opacity-50"
            onClick={() => void applyTarget({ kind: 'reset' })}
          >
            {/* Says what it will actually do: there is no bulk unidentify
                behind this, so with the box ticked it still touches one line. */}
            {lineCount > 1
              ? `Mark ${lineCount === 2 ? 'both lines' : 'these lines'} unidentified`
              : everyLine !== null
                ? 'Mark this line unidentified'
                : 'Mark unidentified'}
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
