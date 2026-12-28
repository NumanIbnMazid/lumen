/**
 * Shared class names for live transcript sentence text (Pulse, overlay, LiveTranscript).
 * Incomplete rows use `--lumen-transcript-partial-text` so in-flight STT reads as provisional.
 */
export function transcriptSentenceTextClass(opts: {
  isComplete: boolean;
  isSpeakingNow: boolean;
  isPlaybackHighlight?: boolean;
  isJumpFlash?: boolean;
}): string {
  const parts = ['px-1.5 py-0.5'];
  if (!opts.isComplete) parts.push('transcript-inflight');
  if (opts.isPlaybackHighlight) parts.push('font-semibold');
  if (opts.isSpeakingNow) parts.push('transcript-active');
  if (opts.isJumpFlash) parts.push('transcript-jump-flash');
  return parts.join(' ');
}

/** Keep a live line in one text node so the browser shapes marks with their letters. */
export function patchTailTextContent(el: HTMLSpanElement, nextText: string): void {
  if (!el.isConnected) return;
  try {
    const text = el.firstChild;
    if (text instanceof Text && !text.nextSibling) {
      if (text.data === nextText) return;
      if (nextText.startsWith(text.data)) {
        text.appendData(nextText.slice(text.length));
      } else {
        text.data = nextText;
      }
    } else {
      el.textContent = nextText;
    }
  } catch {
    // Node detached mid-patch (tail row unmounted) — safe to ignore.
  }
}

/** Keep an exhausted suffix-only tail out of layout until new words arrive. */
export function patchTailVisibility(el: HTMLElement, text: string): void {
  const empty = text.trim().length === 0;
  el.hidden = empty;
  if (empty) el.setAttribute('aria-hidden', 'true');
  else el.removeAttribute('aria-hidden');
}
