import { describe, expect, it } from 'vitest';
import { requestIdFromHeader, safeRequestId } from './recorder.js';

describe('requestIdFromHeader', () => {
  it('trims and drops empty', () => {
    expect(requestIdFromHeader('  abc  ')).toBe('abc');
    expect(requestIdFromHeader('')).toBeUndefined();
    expect(requestIdFromHeader('   ')).toBeUndefined();
    expect(requestIdFromHeader(undefined)).toBeUndefined();
  });
});

describe('safeRequestId', () => {
  it('accepts a bounded, safe token', () => {
    expect(safeRequestId('req-123_ABC.def')).toBe('req-123_ABC.def');
    expect(safeRequestId('  req-1  ')).toBe('req-1'); // trimmed by requestIdFromHeader first
  });

  it('rejects empty / whitespace / missing', () => {
    expect(safeRequestId('')).toBeUndefined();
    expect(safeRequestId('   ')).toBeUndefined();
    expect(safeRequestId(undefined)).toBeUndefined();
  });

  it('rejects unsafe characters (would reflect junk into headers/logs)', () => {
    expect(safeRequestId('a b')).toBeUndefined(); // space
    expect(safeRequestId('a\nb')).toBeUndefined(); // newline (header injection shape)
    expect(safeRequestId('a/b?c')).toBeUndefined();
    expect(safeRequestId('<script>')).toBeUndefined();
    expect(safeRequestId('café')).toBeUndefined(); // non-ascii
  });

  it('rejects oversized ids (keeps logs + headers bounded)', () => {
    expect(safeRequestId('a'.repeat(128))).toBe('a'.repeat(128)); // exactly at the cap
    expect(safeRequestId('a'.repeat(129))).toBeUndefined(); // over the cap
  });
});
