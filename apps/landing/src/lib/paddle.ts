/** Paddle.js checkout events — see developer.paddle.com/paddle-js/events */
export type PaddleCheckoutEvent = {
  name: string;
  type?: string;
  code?: string;
  detail?: string;
  documentation_url?: string;
  data?: unknown;
};

declare global {
  interface Window {
    Paddle?: {
      Environment: { set: (environment: 'sandbox' | 'production') => void };
      Initialize: (opts: {
        token: string;
        eventCallback?: (event: PaddleCheckoutEvent) => void;
      }) => void;
      Checkout: {
        open: (opts: {
          items: Array<{ priceId: string; quantity: number }>;
          customData?: Record<string, string>;
          customer?: { email?: string };
        }) => void;
      };
    };
  }
}

let paddleInitialized = false;
let eventHandler: ((event: PaddleCheckoutEvent) => void) | undefined;

export function setPaddleEventHandler(handler: ((event: PaddleCheckoutEvent) => void) | undefined) {
  eventHandler = handler;
}

/** Human-readable summary for checkout.error / checkout.payment.failed. */
export function formatPaddleEvent(event: PaddleCheckoutEvent): string {
  if (event.code === 'validation' && event.detail === 'transaction_checkout_not_enabled') {
    return (
      'Paddle checkouts are not enabled on this account yet — finish seller onboarding at vendors.paddle.com ' +
      '(verification / activation). For local dev, use the Sandbox dashboard (test_… token) instead of live.'
    );
  }
  if (event.detail) return event.detail;
  if (event.code) return `${event.name}: ${event.code}`;
  return event.name;
}

/** Load paddle.js once. Resolves when `window.Paddle` is available. */
export function loadPaddleScript(): Promise<void> {
  if (window.Paddle) return Promise.resolve();
  return new Promise((resolve, reject) => {
    const existing = document.querySelector('script[data-lumen-paddle]');
    if (existing) {
      existing.addEventListener('load', () => resolve(), { once: true });
      existing.addEventListener('error', () => reject(new Error('Paddle script failed to load')), {
        once: true,
      });
      if (window.Paddle) resolve();
      return;
    }
    const script = document.createElement('script');
    script.src = 'https://cdn.paddle.com/paddle/v2/paddle.js';
    script.async = true;
    script.dataset.lumenPaddle = '1';
    script.onload = () => resolve();
    script.onerror = () => reject(new Error('Paddle script failed to load'));
    document.body.appendChild(script);
  });
}

/**
 * Authenticate Paddle.js for overlay checkout.
 * Sandbox uses Paddle.Environment.set() — not an Initialize() option.
 */
export function initializePaddleCheckout(opts: {
  token: string;
  environment: 'sandbox' | 'production';
}): void {
  const paddle = window.Paddle;
  if (!paddle) throw new Error('Paddle.js is not loaded');
  if (paddleInitialized) return;
  if (opts.environment === 'sandbox') {
    paddle.Environment.set('sandbox');
  }
  paddle.Initialize({
    token: opts.token,
    eventCallback: (event) => {
      if (import.meta.env.DEV) {
        console.log('[paddle]', event);
      }
      eventHandler?.(event);
    },
  });
  paddleInitialized = true;
}

export function openPaddleCheckout(opts: {
  token: string;
  environment: 'sandbox' | 'production';
  priceId: string;
  customData: Record<string, string>;
  customerEmail: string;
}): void {
  initializePaddleCheckout({ token: opts.token, environment: opts.environment });
  window.Paddle?.Checkout.open({
    items: [{ priceId: opts.priceId, quantity: 1 }],
    customData: opts.customData,
    customer: { email: opts.customerEmail },
  });
}
