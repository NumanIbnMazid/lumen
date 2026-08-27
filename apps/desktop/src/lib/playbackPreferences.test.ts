import { describe, expect, it } from 'vitest';
import {
  DEFAULT_RATE,
  DEFAULT_VOLUME,
  PLAYBACK_RATES,
  audioSettings,
  readMuted,
  readRate,
  readVolume,
  writeMuted,
  writeRate,
  writeVolume,
} from './playbackPreferences.js';

function memoryStorage(initial?: Record<string, string>) {
  const map = new Map(Object.entries(initial ?? {}));
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => void map.set(key, value),
  };
}

/** A webview with site data blocked throws rather than returning null. */
const throwingStorage = {
  getItem: () => {
    throw new Error('site data blocked');
  },
  setItem: () => {
    throw new Error('site data blocked');
  },
};

describe('volume', () => {
  it('defaults to full, because a player that starts silent reads as broken', () => {
    expect(readVolume(memoryStorage())).toBe(DEFAULT_VOLUME);
    expect(readVolume(null)).toBe(DEFAULT_VOLUME);
  });

  it('round-trips a chosen level', () => {
    const storage = memoryStorage();
    writeVolume(storage, 0.35);
    expect(readVolume(storage)).toBeCloseTo(0.35);
  });

  it('refuses a stored value that is not a usable gain', () => {
    for (const bad of ['', 'loud', 'NaN', '-0.5', '2', 'Infinity']) {
      expect(readVolume(memoryStorage({ 'lumen:playback-volume': bad })), bad).toBe(DEFAULT_VOLUME);
    }
  });

  it('clamps rather than storing something unplayable', () => {
    const storage = memoryStorage();
    writeVolume(storage, 5);
    expect(readVolume(storage)).toBe(1);
    writeVolume(storage, -3);
    expect(readVolume(storage)).toBe(0);
    writeVolume(storage, Number.NaN);
    expect(readVolume(storage)).toBe(DEFAULT_VOLUME);
  });

  it('keeps a deliberate zero, which is not the same as unset', () => {
    const storage = memoryStorage();
    writeVolume(storage, 0);
    expect(readVolume(storage)).toBe(0);
  });
});

describe('mute', () => {
  it('is off unless it was explicitly turned on', () => {
    expect(readMuted(memoryStorage())).toBe(false);
    expect(readMuted(memoryStorage({ 'lumen:playback-muted': 'yes' }))).toBe(false);
    expect(readMuted(memoryStorage({ 'lumen:playback-muted': '1' }))).toBe(false);
  });

  it('round-trips', () => {
    const storage = memoryStorage();
    writeMuted(storage, true);
    expect(readMuted(storage)).toBe(true);
    writeMuted(storage, false);
    expect(readMuted(storage)).toBe(false);
  });

  /** Unmuting must give back the level you chose, not make you hunt for it. */
  it('is held separately from volume, so unmuting restores the old level', () => {
    const storage = memoryStorage();
    writeVolume(storage, 0.4);
    writeMuted(storage, true);
    expect(readVolume(storage)).toBeCloseTo(0.4);
    expect(audioSettings(readVolume(storage), readMuted(storage))).toEqual({
      volume: 0.4,
      muted: true,
    });
    writeMuted(storage, false);
    expect(audioSettings(readVolume(storage), readMuted(storage))).toEqual({
      volume: 0.4,
      muted: false,
    });
  });
});

describe('speed', () => {
  it('defaults to normal', () => {
    expect(readRate(memoryStorage())).toBe(DEFAULT_RATE);
  });

  it('survives a tab switch, which is the whole point', () => {
    const storage = memoryStorage();
    writeRate(storage, 1.5);
    expect(readRate(storage)).toBe(1.5);
  });

  it('honours only a speed the picker offers', () => {
    for (const rate of PLAYBACK_RATES) {
      const storage = memoryStorage();
      writeRate(storage, rate);
      expect(readRate(storage)).toBe(rate);
    }
    // A speed no control can produce is not honoured on the way in or out.
    const storage = memoryStorage();
    writeRate(storage, 3);
    expect(readRate(storage)).toBe(DEFAULT_RATE);
    expect(readRate(memoryStorage({ 'lumen:playback-rate': '9' }))).toBe(DEFAULT_RATE);
    expect(readRate(memoryStorage({ 'lumen:playback-rate': 'fast' }))).toBe(DEFAULT_RATE);
  });
});

describe('a webview where storage throws', () => {
  it('still yields usable settings and never throws', () => {
    expect(() => writeVolume(throwingStorage, 0.5)).not.toThrow();
    expect(() => writeMuted(throwingStorage, true)).not.toThrow();
    expect(() => writeRate(throwingStorage, 1.5)).not.toThrow();
    expect(readVolume(throwingStorage)).toBe(DEFAULT_VOLUME);
    expect(readMuted(throwingStorage)).toBe(false);
    expect(readRate(throwingStorage)).toBe(DEFAULT_RATE);
  });
});
