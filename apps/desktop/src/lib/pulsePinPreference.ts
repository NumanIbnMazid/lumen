/**
 * Whether the recording window should sit above other applications.
 *
 * On a single screen the recording window is only useful while the reader works
 * in something else, and it used to sink behind whatever they clicked
 * (LUM-0249). The preference is per-viewer chrome rather than meeting data, so
 * it lives in `localStorage` beside the other view preferences — but Pulse runs
 * in its own webview where storage can be unavailable, so every access has to
 * survive throwing.
 */
const PIN_KEY = 'lumen:pulse-always-on-top';

/** Defaults to unpinned: a window that will not get out of the way is its own nuisance. */
export function readPinPreference(storage: Pick<Storage, 'getItem'> | null): boolean {
  if (!storage) return false;
  try {
    return storage.getItem(PIN_KEY) === 'true';
  } catch {
    return false;
  }
}

export function writePinPreference(
  storage: Pick<Storage, 'setItem'> | null,
  pinned: boolean
): void {
  if (!storage) return;
  try {
    storage.setItem(PIN_KEY, pinned ? 'true' : 'false');
  } catch {
    // A viewer with site data blocked still gets a working toggle for this
    // session; only the memory of it across reopens is lost.
  }
}
