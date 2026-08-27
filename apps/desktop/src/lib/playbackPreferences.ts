/**
 * Playback preferences that outlive a tab switch (LUM-0255).
 *
 * Volume, mute and speed are properties of how this person listens, not of the
 * recording they happen to be playing. Holding them in component state meant
 * they reset every time the playback tab unmounted — so the speed you chose was
 * gone the moment you looked at the transcript and came back.
 *
 * Per-viewer chrome, so `localStorage` beside the other view preferences. Every
 * access is wrapped: a webview with site data blocked throws rather than
 * returning null, and losing a preference must never break playback.
 */

const VOLUME_KEY = 'lumen:playback-volume';
const MUTED_KEY = 'lumen:playback-muted';
const RATE_KEY = 'lumen:playback-rate';

export const DEFAULT_VOLUME = 1;
export const DEFAULT_RATE = 1;

/** The speeds the picker offers. Reading back anything else is not honoured. */
export const PLAYBACK_RATES = [0.75, 1, 1.25, 1.5, 2] as const;

type ReadableStorage = Pick<Storage, 'getItem'> | null;
type WritableStorage = Pick<Storage, 'setItem'> | null;

function read(storage: ReadableStorage, key: string): string | null {
  if (!storage) return null;
  try {
    return storage.getItem(key);
  } catch {
    return null;
  }
}

function write(storage: WritableStorage, key: string, value: string): void {
  if (!storage) return;
  try {
    storage.setItem(key, value);
  } catch {
    // A viewer with site data blocked still gets a working control for this
    // session; only the memory of it across mounts is lost.
  }
}

/**
 * Volume as a 0–1 gain. Anything unparseable, out of range, or NaN falls back
 * to full volume — silence is the one wrong answer here, because a player that
 * starts silent reads as broken rather than as quiet.
 */
export function readVolume(storage: ReadableStorage): number {
  const raw = read(storage, VOLUME_KEY);
  // An empty or blank value is unset, not silence. `Number('')` is 0, which
  // would otherwise start the player muted with no way to tell why.
  if (raw === null || raw.trim() === '') return DEFAULT_VOLUME;
  const value = Number(raw);
  if (!Number.isFinite(value) || value < 0 || value > 1) return DEFAULT_VOLUME;
  return value;
}

export function writeVolume(storage: WritableStorage, volume: number): void {
  const clamped = Number.isFinite(volume) ? Math.min(1, Math.max(0, volume)) : DEFAULT_VOLUME;
  write(storage, VOLUME_KEY, String(clamped));
}

export function readMuted(storage: ReadableStorage): boolean {
  return read(storage, MUTED_KEY) === 'true';
}

export function writeMuted(storage: WritableStorage, muted: boolean): void {
  write(storage, MUTED_KEY, muted ? 'true' : 'false');
}

/** Only a rate the picker actually offers is honoured. */
export function readRate(storage: ReadableStorage): number {
  const value = Number(read(storage, RATE_KEY));
  return (PLAYBACK_RATES as readonly number[]).includes(value) ? value : DEFAULT_RATE;
}

export function writeRate(storage: WritableStorage, rate: number): void {
  if (!(PLAYBACK_RATES as readonly number[]).includes(rate)) return;
  write(storage, RATE_KEY, String(rate));
}

/**
 * What the `<audio>` element should be set to.
 *
 * Muting is kept separate from volume rather than folded into a gain of 0, so
 * unmuting restores the level you had chosen instead of leaving you to hunt for
 * it again.
 */
export function audioSettings(volume: number, muted: boolean): { volume: number; muted: boolean } {
  return { volume: Math.min(1, Math.max(0, volume)), muted };
}
