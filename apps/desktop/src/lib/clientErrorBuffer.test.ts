import { beforeEach, describe, expect, it } from 'vitest';
import {
  clearClientErrorBuffer,
  getRecentClientErrors,
  recordClientError,
} from './clientErrorBuffer.js';
import { describeUnknownError } from './userFacingError.js';

describe('clientErrorBuffer', () => {
  beforeEach(clearClientErrorBuffer);
  it('shows placeholder when empty and clears captured reports', () => {
    expect(getRecentClientErrors()).toContain('no recent UI errors');
    recordClientError('network timeout');
    clearClientErrorBuffer();
    expect(getRecentClientErrors()).toContain('no recent UI errors');
  });
  it('preserves the exact reference and timestamp of an existing report', () => {
    const report = describeUnknownError('fetch failed', { command: 'get_settings' });
    expect(recordClientError(report)).toBe(report);
    expect(getRecentClientErrors()).toBe(report.copyReportText);
    expect(getRecentClientErrors()).toContain(`Reference: ${report.reference}`);
    expect(getRecentClientErrors()).toContain(`Time: ${report.time}`);
  });
  it('retains at most 40 reports and drops the oldest', () => {
    const reports = Array.from({ length: 45 }, () => recordClientError('network timeout'));
    const text = getRecentClientErrors();
    expect(text.match(/Reference:/g)).toHaveLength(40);
    expect(text).toContain(reports[5]?.reference);
    expect(text).toContain(reports[44]?.reference);
    expect(text).not.toContain(reports[4]?.reference);
  });
  it('never retains private text from legacy string callers or forged reports', () => {
    const privateText = 'Synthetic meeting Orchard merger, Morgan, api_key=synthetic-secret';
    recordClientError(
      `EACCES /Users/alice/${privateText}.wav alice@example.com Bearer synthetic-token`
    );
    recordClientError(privateText);
    recordClientError({
      title: privateText,
      userMessage: privateText,
      copyReportText: privateText,
      reference: privateText,
    });
    const text = getRecentClientErrors();
    for (const value of [privateText, '/Users/alice', 'alice@example.com', 'synthetic-token'])
      expect(text).not.toContain(value);
    expect(text).toContain('Code: FILE_ACCESS');
    expect(text).toContain('Code: UNEXPECTED');
  });
});
