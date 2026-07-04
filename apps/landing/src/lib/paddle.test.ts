import { describe, expect, it } from 'vitest';
import { formatPaddleEvent } from './paddle.js';

describe('formatPaddleEvent', () => {
  it('maps transaction_checkout_not_enabled from Paddle checkout.error', () => {
    const msg = formatPaddleEvent({
      name: 'checkout.error',
      type: 'api_error',
      code: 'transaction_checkout_not_enabled',
      detail:
        "Checkouts aren't enabled for this account. This typically means that you haven't fully completed the Paddle onboarding process.",
    });
    expect(msg).toContain('not enabled');
    expect(msg).toContain('Sandbox');
  });

  it('maps transaction_default_checkout_url_not_set with configured URL', () => {
    const msg = formatPaddleEvent(
      {
        name: 'checkout.error',
        code: 'transaction_default_checkout_url_not_set',
        detail: 'Default checkout URL has not been set.',
      },
      { defaultCheckoutUrl: 'http://127.0.0.1:1450/checkout?plan=starter' }
    );
    expect(msg).toContain('Default payment link');
    expect(msg).toContain('http://127.0.0.1:1450/checkout?plan=starter');
  });

  it('maps transaction_price_not_found from checkout.error detail', () => {
    expect(
      formatPaddleEvent({
        name: 'checkout.error',
        code: 'transaction_price_not_found',
        detail: 'One or more provided price_ids could not be found, provided: pri_01abc',
      })
    ).toContain('Sandbox and Live are separate');
  });

  it('prefers detail when code is unknown', () => {
    expect(
      formatPaddleEvent({
        name: 'checkout.error',
        code: 'invalid_email_address',
        detail: "The email address supplied isn't valid.",
      })
    ).toBe("The email address supplied isn't valid.");
  });
});
