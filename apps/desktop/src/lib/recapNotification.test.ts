import { describe, expect, it } from 'vitest';
import { recapNotificationBody, shouldNotifyRecapReady } from './recapNotification.js';

describe('when a recap-ready notification is worth sending', () => {
  const base = { permissionGranted: true, windowFocused: false, succeeded: true };

  it('sends when the reader is elsewhere, which is the entire point', () => {
    expect(shouldNotifyRecapReady(base)).toBe(true);
  });

  /** The recap tab is already on screen and updates itself. */
  it('stays quiet while the window is focused', () => {
    expect(shouldNotifyRecapReady({ ...base, windowFocused: true })).toBe(false);
  });

  it('stays quiet without permission rather than throwing', () => {
    expect(shouldNotifyRecapReady({ ...base, permissionGranted: false })).toBe(false);
  });

  /** A failed recap is not good news and must not be announced as ready. */
  it('does not announce a recap that failed', () => {
    expect(shouldNotifyRecapReady({ ...base, succeeded: false })).toBe(false);
    expect(
      shouldNotifyRecapReady({ ...base, succeeded: false, windowFocused: false })
    ).toBe(false);
  });
});

describe('what the notification says', () => {
  it('names the meeting so it is actionable from the notification centre', () => {
    expect(recapNotificationBody('Weekly planning')).toBe(
      'Your recap for “Weekly planning” is ready.'
    );
  });

  it('falls back cleanly when the meeting has no title yet', () => {
    for (const empty of [null, undefined, '', '   ']) {
      expect(recapNotificationBody(empty)).toBe('Your recap is ready.');
    }
  });

  it('collapses whitespace so a pasted title does not wrap oddly', () => {
    expect(recapNotificationBody('  Weekly   planning \n call ')).toBe(
      'Your recap for “Weekly planning call” is ready.'
    );
  });

  /**
   * Cut by characters, not code units. `slice` would split an emoji or orphan a
   * Bengali vowel sign, which is the defect LUM-0253 fixed in the transcript.
   */
  it('shortens a long title without splitting a character', () => {
    const long = `${'a'.repeat(80)}`;
    const body = recapNotificationBody(long);
    expect(body).toContain('…');
    expect(body.length).toBeLessThan(long.length + 30);

    const emoji = '😀'.repeat(80);
    const emojiBody = recapNotificationBody(emoji);
    // A split surrogate pair would show as a replacement character.
    expect(emojiBody).not.toContain('�');
    expect([...emojiBody].filter((c) => c === '😀')).toHaveLength(60);

    const bengali = 'জানেন '.repeat(40);
    expect(recapNotificationBody(bengali)).not.toContain('�');
  });
});
