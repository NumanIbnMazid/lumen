/** Paddle.js checkout events — see developer.paddle.com/paddle-js/events */
export type PaddleCheckoutEvent = {
  name: string;
  type?: string;
  code?: string;
  detail?: string;
  documentation_url?: string;
  data?: {
    transaction_id?: string;
    status?: string;
    customer?: { id?: string; email?: string };
    items?: Array<{ product?: { name?: string }; price_name?: string }>;
  };
};

declare global {
  interface Window {
    Paddle?: {
      Environment: { set: (environment: 'sandbox' | 'production') => void };
      Initialize: (opts: {
        token: string;
        checkout?: {
          settings?: {
            displayMode?: 'overlay' | 'inline';
            successUrl?: string;
          };
        };
        eventCallback?: (event: PaddleCheckoutEvent) => void;
      }) => void;
      Checkout: {
        open: (opts: {
          items: Array<{ priceId: string; quantity: number }>;
          customData?: Record<string, string>;
          customer?: { email?: string };
          settings?: { successUrl?: string };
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

/** Reset init state (tests only). */
export function resetPaddleCheckoutForTests(): void {
  paddleInitialized = false;
  eventHandler = undefined;
}

const PADDLE_ERROR_GUIDE: Record<string, string> = {
  transaction_checkout_not_enabled:
    'Paddle checkouts are not enabled on this account yet. Finish seller verification at vendors.paddle.com (live) or use Sandbox with a test_… client token and sandbox price ids for local dev.',
  checkout_domain_not_approved:
    'This site is not on your Paddle approved domains list. Sandbox: skip Website approval and set Default payment link only. If checkout still fails locally, tunnel with ngrok and add that subdomain under Website approval (domain only, e.g. abc123.ngrok-free.app). Live: add your production domain there (no https:// or paths).',
  transaction_default_checkout_url_not_set:
    'Set a Default payment link in Paddle → Checkout → Checkout settings (e.g. http://127.0.0.1:1450/checkout?plan=starter).',
  transaction_price_not_found:
    'Paddle cannot find this price id in the account/environment you are using. Sandbox and Live are separate: copy pri_… from sandbox-vendors.paddle.com when using a test_… token. Recreate the price in Sandbox if it was archived or copied from the live dashboard.',
};

/** Human-readable summary for checkout.error / checkout.payment.failed. */
export function formatPaddleEvent(
  event: PaddleCheckoutEvent,
  opts?: { defaultCheckoutUrl?: string }
): string {
  const code = event.code?.trim();
  if (code === 'transaction_default_checkout_url_not_set') {
    const url = opts?.defaultCheckoutUrl ?? 'http://127.0.0.1:1450/checkout?plan=starter';
    return `Paddle needs a Default payment link. In Paddle → Checkout → Checkout settings, paste this URL exactly:\n${url}`;
  }
  if (code && PADDLE_ERROR_GUIDE[code]) return PADDLE_ERROR_GUIDE[code];
  if (code === 'transaction_checkout_not_enabled' && event.detail) {
    return `${event.detail} Use Sandbox (test_… token) for local dev, or complete live seller onboarding.`;
  }
  if (
    code === 'transaction_price_not_found' ||
    event.detail?.includes('price_ids could not be found') ||
    (event.detail?.includes('price ID') && event.detail?.includes('could not be found'))
  ) {
    return PADDLE_ERROR_GUIDE.transaction_price_not_found ?? event.detail ?? event.name;
  }
  if (event.detail) return event.detail;
  if (code) return `${event.name}: ${code}`;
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

function checkoutSuccessUrl(): string {
  if (typeof window === 'undefined') return 'http://127.0.0.1:1450/account?checkout=complete';
  return `${window.location.origin}/account?checkout=complete`;
}

/**
 * Authenticate Paddle.js for overlay checkout.
 * Sandbox uses Paddle.Environment.set() — not an Initialize() option.
 */
export function initializePaddleCheckout(opts: {
  token: string;
  environment: 'sandbox' | 'production';
  successUrl?: string;
}): void {
  const paddle = window.Paddle;
  if (!paddle) throw new Error('Paddle.js is not loaded');
  if (paddleInitialized) return;
  if (opts.environment === 'sandbox') {
    paddle.Environment.set('sandbox');
  }
  const successUrl = opts.successUrl ?? checkoutSuccessUrl();
  paddle.Initialize({
    token: opts.token,
    checkout: {
      settings: {
        displayMode: 'overlay',
        successUrl,
      },
    },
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
  successUrl?: string;
}): void {
  const successUrl = opts.successUrl ?? checkoutSuccessUrl();
  initializePaddleCheckout({
    token: opts.token,
    environment: opts.environment,
    successUrl,
  });
  window.Paddle?.Checkout.open({
    items: [{ priceId: opts.priceId, quantity: 1 }],
    customData: opts.customData,
    customer: { email: opts.customerEmail },
    settings: { successUrl },
  });
}
