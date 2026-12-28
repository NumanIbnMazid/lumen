import { describe, expect, it, vi } from 'vitest';
import { describeUnknownError, parseQuotaBlockedReason } from './userFacingError.js';

describe('actionable safe reports', () => {
  it.each([
    'The backup changed after preview. Preview cleanup again.',
    'Could not remove /private/synthetic-meeting/audio.wav; token=secret-value',
  ])('gives cleanup recovery without claiming nothing was deleted: %s', (reason) => {
    const result = describeUnknownError(reason, { command: 'cleanup_personal_backups' });
    expect(result.code).toBe('BACKUP_CLEANUP');
    expect(result.action).toBe('Remove older backup copies');
    expect(result.userMessage).toContain('Cleanup pending');
    expect(result.userMessage).toContain('may already have been removed');
    expect(result.userMessage).not.toContain('restoring');
    expect(JSON.stringify(result)).not.toContain('synthetic-meeting');
    expect(JSON.stringify(result)).not.toContain('secret-value');
  });

  it('identifies optional captions setup without calling it a recording failure', () => {
    const result = describeUnknownError(
      { error: { message: 'LIVE_CAPTIONS_NOT_CONFIGURED:soniox' } },
      { command: 'start_transcription' }
    );
    expect(result.code).toBe('CAPTIONS_NOT_CONFIGURED');
    expect(result.userMessage).toContain('Soniox');
    expect(result.userMessage).toContain('Settings');
    expect(result.action).toBe('Start live captions');
    expect(result.copyReportText).toContain('Command: start_transcription');
    expect(result.copyReportText).toContain(`Reference: ${result.reference}`);
    expect(result.copyReportText).toContain(`Time: ${result.time}`);
  });
  it.each([
    [{ cause: new Error('No Soniox API key configured') }, 'CAPTIONS_NOT_CONFIGURED'],
    [{ error: { code: 'invalid_api_key' }, status: 401 }, 'PROVIDER_AUTH'],
    [{ response: { status: 429 } }, 'PROVIDER_LIMIT'],
    [{ cause: { code: 'ENOSPC' } }, 'STORAGE_FULL'],
    ['microphone permission denied', 'CAPTURE_PERMISSION'],
    [
      'macOS microphone permission denied: allow Lumen in System Settings > Privacy & Security > Microphone, then try again.',
      'CAPTURE_PERMISSION',
    ],
    [
      'no transcript lines were produced for 14s of audio (completion state: complete)',
      'NO_SPEECH_DETECTED',
    ],
    [
      'no transcript lines were produced for 14s of audio (completion state: incomplete)',
      'NETWORK',
    ],
    [
      'no transcript lines were produced for 30s of audio (12s could not be delivered to Soniox in time)',
      'NETWORK',
    ],
    ['No input device available', 'AUDIO_DEVICE'],
    [{ message: 'SQLITE_BUSY' }, 'DATABASE_BUSY'],
    ['window not found', 'WINDOW_ERROR'],
    ['invalid configuration', 'CONFIGURATION'],
    [{ response: { status: '403' } }, 'SERVICE_ACCESS'],
    ['Browser preview cannot write backup files. Use the desktop app.', 'DESKTOP_REQUIRED'],
    ['Command export_summary not found', 'COMMAND_UNAVAILABLE'],
    ['The selected folder is unavailable. Reconnect the drive and retry.', 'FILE_ACCESS'],
    ['The backup changed after preview. Preview it again before restoring.', 'BACKUP_INTEGRITY'],
    ['offline', 'NETWORK'],
    ['INVALID_AI_RESPONSE', 'INVALID_AI_RESPONSE'],
  ])('classifies known cause %j', (input, expected) => {
    const result = describeUnknownError(input);
    expect(result.code).toBe(expected);
    expect(result.userMessage.length).toBeGreaterThan(25);
  });
  it('retains a known quota reason through nested Error envelopes and rejects unrecognized reason types', () => {
    const result = describeUnknownError({
      cause: new Error('quota_blocked: {"reason":"minutes_exhausted"}'),
    });
    expect(result.userMessage).toContain('transcription minutes');
    for (const reason of [true, 1, { message: 'private' }, ['minutes_exhausted'], '__proto__']) {
      expect(parseQuotaBlockedReason(`quota_blocked: ${JSON.stringify({ reason })}`)).toBeNull();
    }
  });
  it('distinguishes generic browser permission from microphone permission', () => {
    expect(
      describeUnknownError({ name: 'NotAllowedError' }, { command: 'copy_diagnostics' }).code
    ).toBe('PERMISSION_REQUIRED');
    expect(
      describeUnknownError({ name: 'NotAllowedError' }, { command: 'start_recording' }).code
    ).toBe('CAPTURE_PERMISSION');
    expect(
      describeUnknownError({ name: 'NotReadableError' }, { command: 'start_recording' }).code
    ).toBe('AUDIO_DEVICE');
    expect(
      describeUnknownError({ name: 'NotReadableError' }, { command: 'export_transcript' }).code
    ).toBe('FILE_ACCESS');
  });
  it.each([
    [
      'Add your OpenAI API key in Settings → AI & summaries → Personal AI.',
      'AI_CONFIGURATION',
      'OpenAI',
    ],
    [
      'Add your Anthropic API key in Settings → AI & summaries → Personal AI.',
      'AI_CONFIGURATION',
      'Anthropic',
    ],
    [
      'Add your AssemblyAI API key in Settings → AI & summaries → Personal AI.',
      'AI_CONFIGURATION',
      'AssemblyAI',
    ],
    [
      'Enable sending meeting text to Claude Code in Settings → AI & summaries → Personal AI first.',
      'AI_CONSENT_REQUIRED',
      'Review',
    ],
    [
      'Claude Code was not found. Set its executable in Settings → AI & summaries.',
      'AI_CLI_SETUP',
      'executable',
    ],
    [
      'Claude Code could not complete the request. Check its sign-in, usage limit and installation in the official CLI.',
      'AI_CLI_REQUEST',
      'sign-in',
    ],
    ['Claude Code timed out.', 'AI_TIMEOUT', 'shorter'],
    ['Enter a valid Claude Code model ID.', 'AI_MODEL_CONFIGURATION', 'model ID'],
    [
      'This model/connection does not have verified support for that reasoning effort.',
      'AI_MODEL_CONFIGURATION',
      'Provider default',
    ],
    ['The API key contains invalid characters.', 'AI_CONFIGURATION', 'Re-enter'],
    ['The AI request is too large.', 'AI_REQUEST_LIMIT', 'shorter'],
  ])('preserves safe Personal AI recovery for %s', (nativeMessage, code, guidance) => {
    const result = describeUnknownError(`PERSONAL_AI: ${nativeMessage}`, {
      command: 'send_personal_chat',
    });
    expect(result.code).toBe(code);
    expect(result.userMessage).toContain(guidance);
    expect(result.action).toBe('Send AI chat message');
  });
  it('does not trust a PERSONAL_AI prefix to make arbitrary content shareable', () => {
    const report = describeUnknownError(
      'PERSONAL_AI: Synthetic private transcript from Morgan and api_key=synthetic-secret'
    );
    expect(report.code).toBe('UNEXPECTED');
    expect(JSON.stringify(report)).not.toContain('Morgan');
    expect(JSON.stringify(report)).not.toContain('synthetic-secret');
  });
  it('never copies arbitrary messages, userMessage fields, context or unknown quota reasons', () => {
    const privateText = 'Synthetic meeting Orchard merger with Morgan, api_key=synthetic-secret';
    for (const input of [
      privateText,
      { userMessage: privateText, message: privateText, args: { title: privateText } },
      `quota_blocked: ${JSON.stringify({ reason: privateText })}`,
      { code: privateText, name: privateText, stack: privateText },
    ]) {
      const result = describeUnknownError(input, { command: privateText });
      expect(JSON.stringify(result)).not.toContain(privateText);
      expect(result.copyReportText.length).toBeLessThan(1600);
    }
    expect(parseQuotaBlockedReason(`quota_blocked: {"reason":"private meeting"}`)).toBeNull();
  });
  it('preserves a safe technical signature but does not invent an unknown cause', () => {
    const result = describeUnknownError(new TypeError('Synthetic confidential transcript'), {
      command: 'stop_recording',
    });
    expect(result.code).toBe('UNEXPECTED');
    expect(result.copyReportText).toContain('TypeError');
    expect(result.copyReportText).toContain('Stop recording');
    expect(result.userMessage).toContain('cause');
    expect(result.copyReportText).not.toContain('confidential');
    expect(describeUnknownError(result)).toBe(result);
  });
  it('bounds cyclic, huge and hostile object inspection without executing getters or toJSON', () => {
    const getter = vi.fn(() => {
      throw new Error('do not call');
    });
    const cycle: Record<string, unknown> = { message: 'x'.repeat(100000) };
    cycle.cause = cycle;
    const hostile = Object.defineProperty({ toJSON: getter }, 'message', { get: getter });
    for (const value of [
      cycle,
      hostile,
      new Proxy(
        {},
        {
          getOwnPropertyDescriptor() {
            throw new Error('blocked');
          },
        }
      ),
      null,
      7,
    ]) {
      expect(() => describeUnknownError(value)).not.toThrow();
      expect(describeUnknownError(value).copyReportText.length).toBeLessThan(1600);
    }
    expect(getter).not.toHaveBeenCalled();
  });
});

describe('Claude Code authentication preflight reports', () => {
  it.each([
    ['Claude Code is not signed in.', 'AI_CLI_SIGN_IN', 'claude auth login'],
    ['Could not verify Claude Code sign-in.', 'AI_CLI_STATUS', 'claude auth status'],
  ])('keeps %s distinct from a generic request failure', (message, code, command) => {
    const report = describeUnknownError(
      { cause: new Error(`PERSONAL_AI: Claude Code could not complete the request. ${message}`) },
      { command: 'generate_summary' }
    );
    expect(report.code).toBe(code);
    expect(report.userMessage).toContain(command);
    expect(report.action).toBe('Generate recap');
    expect(report.copyReportText).toContain(`Code: ${code}`);
    expect(report.copyReportText).toContain(command);
  });

  it('distinguishes Claude Desktop sign-in and never copies account output', () => {
    const report = describeUnknownError(
      'Claude Code is not signed in. SYNTHETIC_PRIVATE_ACCOUNT account@example.invalid authMethod=synthetic-private-method'
    );
    expect(report.code).toBe('AI_CLI_SIGN_IN');
    expect(report.userMessage).toContain('Claude Desktop');
    expect(report.userMessage).toContain('claude auth login');
    expect(JSON.stringify(report)).not.toContain('SYNTHETIC_PRIVATE_ACCOUNT');
    expect(JSON.stringify(report)).not.toContain('account@example.invalid');
    expect(JSON.stringify(report)).not.toContain('synthetic-private-method');
  });

  it('does not call an unverifiable status signed out or advise a new login', () => {
    const report = describeUnknownError({
      message: 'Could not verify Claude Code sign-in. SYNTHETIC_PRIVATE_STATUS_BODY',
    });
    expect(report.code).toBe('AI_CLI_STATUS');
    expect(report.userMessage).toContain('claude auth status');
    expect(report.userMessage).toContain('update');
    expect(report.userMessage).not.toContain('claude auth login');
    expect(report.userMessage).not.toContain('not signed in');
    expect(report.copyReportText).not.toContain('SYNTHETIC_PRIVATE_STATUS_BODY');
  });
});
