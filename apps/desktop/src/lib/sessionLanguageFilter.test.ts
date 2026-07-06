import { describe, expect, it } from 'vitest';
import type { SessionRow } from '../hooks/useSessions.js';
import { availableLanguageCodes, filterSessionsByLanguage } from './sessionLanguageFilter.js';

function row(
  id: string,
  declaredLanguage?: string | null,
  detectedLanguage?: string | null
): SessionRow {
  return {
    id,
    title: id,
    status: 'done',
    createdAt: 0,
    startedAt: null,
    endedAt: null,
    durationMs: null,
    segmentCount: 0,
    ...(declaredLanguage !== undefined ? { declaredLanguage } : {}),
    ...(detectedLanguage !== undefined ? { detectedLanguage } : {}),
  };
}

describe('availableLanguageCodes', () => {
  it('collects distinct declared + detected codes, lowercased', () => {
    const codes = availableLanguageCodes([row('a', 'EN'), row('b', 'bn'), row('c', 'en')]);
    expect(codes.sort()).toEqual(['bn', 'en']);
  });

  it('excludes the auto sentinel but keeps the detected language of an auto meeting', () => {
    const codes = availableLanguageCodes([row('a', 'auto', 'hi'), row('b', 'auto', null)]);
    expect(codes).toEqual(['hi']);
  });

  it('ignores legacy meetings with no language', () => {
    expect(availableLanguageCodes([row('a'), row('b', null, null)])).toEqual([]);
  });
});

describe('filterSessionsByLanguage', () => {
  const sessions = [row('manual-bn', 'bn'), row('auto-hi', 'auto', 'hi'), row('legacy')];

  it('empty code returns all sessions unchanged', () => {
    expect(filterSessionsByLanguage(sessions, '')).toBe(sessions);
  });

  it('matches on declared language', () => {
    expect(filterSessionsByLanguage(sessions, 'bn').map((s) => s.id)).toEqual(['manual-bn']);
  });

  it('matches an auto meeting by its detected language, case-insensitively', () => {
    expect(filterSessionsByLanguage(sessions, 'HI').map((s) => s.id)).toEqual(['auto-hi']);
  });

  it('a code no session uses yields an empty list', () => {
    expect(filterSessionsByLanguage(sessions, 'ja')).toEqual([]);
  });
});
