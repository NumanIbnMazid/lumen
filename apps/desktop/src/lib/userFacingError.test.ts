import { describe, expect, it } from 'vitest';

import { describeUnknownError, isOAuthFlowSupersededError } from './userFacingError.js';

describe('describeUnknownError', () => {
  it('maps foreign key constraint to DATA_CONSTRAINT', () => {
    const e = describeUnknownError(new Error('foreign key constraint failed'));
    expect(e.code).toBe('DATA_CONSTRAINT');
    expect(e.title).toMatch(/could not complete/i);
    expect(e.copyReportText).toContain('DATA_CONSTRAINT');
  });

  it('maps unique constraint to DATABASE_ERROR', () => {
    const e = describeUnknownError('unique constraint failed');
    expect(e.code).toBe('DATABASE_ERROR');
    expect(e.userMessage).toMatch(/library/i);
  });

  it('maps permission denied to FILE_ACCESS', () => {
    const e = describeUnknownError('Error: permission denied opening path');
    expect(e.code).toBe('FILE_ACCESS');
    expect(e.title).toMatch(/file access/i);
  });

  it('maps network failures to NETWORK', () => {
    const e = describeUnknownError('fetch failed: connection refused');
    expect(e.code).toBe('NETWORK');
  });

  it('maps sqlite mentions to DATABASE_ERROR', () => {
    const e = describeUnknownError('rusqlite error: disk i/o');
    expect(e.code).toBe('DATABASE_ERROR');
  });

  it('maps noisy OAuth loopback errors to SIGNIN_CLOUD without echoing the port', () => {
    const e = describeUnknownError(
      'Could not listen for OAuth on port 57483 (Address already in use (os error 48))'
    );
    expect(e.code).toBe('SIGNIN_CLOUD');
    expect(e.userMessage).not.toMatch(/57483/);
    expect(e.userMessage).not.toMatch(/address already in use/i);
    expect(e.userMessage).toMatch(/diagnostic report/i);
  });

  it('maps invalid login messages to SIGNIN_CREDENTIALS', () => {
    const e = describeUnknownError('auth HTTP 400: Invalid login credentials');
    expect(e.code).toBe('SIGNIN_CREDENTIALS');
    expect(e.userMessage).toMatch(/password/i);
  });

  it('still classifies foreign key when the message includes a home path', () => {
    const e = describeUnknownError(
      'foreign key constraint failed while touching /Users/tester/secret/file.wav'
    );
    expect(e.code).toBe('DATA_CONSTRAINT');
  });

  it('handles nullish reason as unexpected', () => {
    const e = describeUnknownError(null);
    expect(e.code).toBe('UNEXPECTED');
    expect(e.copyReportText).toContain('UNEXPECTED');
  });

  it('maps install device removal to DEVICE_SETTINGS', () => {
    const e = describeUnknownError(
      'This computer is running Lumen and cannot be removed from the device list.'
    );
    expect(e.code).toBe('DEVICE_SETTINGS');
    expect(e.title).toBe('Cannot remove this device');
  });

  it('includes a reference line in copy text', () => {
    const e = describeUnknownError('something weird');
    expect(e.copyReportText).toMatch(/Reference:/);
  });
});

describe('isOAuthFlowSupersededError', () => {
  it('detects superseded OAuth flow marker', () => {
    expect(isOAuthFlowSupersededError('oauth_flow_superseded')).toBe(true);
    expect(isOAuthFlowSupersededError(new Error('oauth_flow_superseded'))).toBe(true);
    expect(isOAuthFlowSupersededError('another login session is active')).toBe(false);
  });
});
