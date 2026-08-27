import { describe, expect, it } from 'vitest';
import { readPinPreference, writePinPreference } from './pulsePinPreference.js';

function memoryStorage(initial?: Record<string, string>) {
  const map = new Map(Object.entries(initial ?? {}));
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => void map.set(key, value),
    read: (key: string) => map.get(key) ?? null,
  };
}

/** A webview with site data blocked throws on access rather than returning null. */
const throwingStorage = {
  getItem: () => {
    throw new Error('site data blocked');
  },
  setItem: () => {
    throw new Error('site data blocked');
  },
};

describe('pulse pin preference', () => {
  it('defaults to unpinned, because a window that will not move is its own nuisance', () => {
    expect(readPinPreference(memoryStorage())).toBe(false);
    expect(readPinPreference(null)).toBe(false);
  });

  it('remembers a pin across reopens', () => {
    const storage = memoryStorage();
    writePinPreference(storage, true);
    expect(readPinPreference(storage)).toBe(true);
    writePinPreference(storage, false);
    expect(readPinPreference(storage)).toBe(false);
  });

  it('reads only an exact true, so unrelated values do not pin the window', () => {
    expect(readPinPreference(memoryStorage({ 'lumen:pulse-always-on-top': 'yes' }))).toBe(false);
    expect(readPinPreference(memoryStorage({ 'lumen:pulse-always-on-top': '1' }))).toBe(false);
    expect(readPinPreference(memoryStorage({ 'lumen:pulse-always-on-top': 'true' }))).toBe(true);
  });

  it('survives a webview where storage throws', () => {
    expect(() => writePinPreference(throwingStorage, true)).not.toThrow();
    expect(readPinPreference(throwingStorage)).toBe(false);
  });
});
