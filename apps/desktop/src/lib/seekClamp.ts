/**
 * Clamp a playback ±skip target (seconds) for the audio/video tape controls.
 *
 * `rawDurationS` is `HTMLMediaElement.duration`, which is **NaN** on WebView2 until
 * metadata loads. The old `Math.min(audio.duration || 0, …)` turned that NaN into 0
 * (`NaN || 0 === 0`), so every +/- skip snapped the playhead to 0:00. Instead cap
 * against the finite tape-clock duration (which carries the app's duration fallback),
 * and if even that is unknown fall back to +Infinity — the browser clamps `currentTime`
 * to the real duration anyway, so a forward skip still moves forward.
 */
export function clampSeekSeconds(
  currentTimeS: number,
  deltaS: number,
  rawDurationS: number,
  fallbackDurationS: number
): number {
  const capS =
    Number.isFinite(rawDurationS) && rawDurationS > 0
      ? rawDurationS
      : fallbackDurationS > 0
        ? fallbackDurationS
        : Number.POSITIVE_INFINITY;
  const start = Number.isFinite(currentTimeS) ? currentTimeS : 0;
  return Math.max(0, Math.min(capS, start + deltaS));
}
