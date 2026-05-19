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
  if (opts.isSpeakingNow) parts.push('transcript-active inline');
  if (opts.isJumpFlash) parts.push('transcript-jump-flash');
  return parts.join(' ');
}
