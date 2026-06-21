const TXN_KEY = 'lumen_pending_checkout_txn';
const AUTH_KEY = 'lumen_pending_checkout_auth';

export interface CheckoutAuthSnapshot {
  accessToken: string;
  userId: string;
}

function readJson<T>(key: string): T | null {
  try {
    const raw = sessionStorage.getItem(key);
    if (!raw) return null;
    return JSON.parse(raw) as T;
  } catch {
    return null;
  }
}

export function stashCheckoutAuth(auth: CheckoutAuthSnapshot): void {
  try {
    sessionStorage.setItem(AUTH_KEY, JSON.stringify(auth));
  } catch {
    /* private mode / blocked storage */
  }
}

export function readCheckoutAuth(): CheckoutAuthSnapshot | null {
  const parsed = readJson<CheckoutAuthSnapshot>(AUTH_KEY);
  if (!parsed?.accessToken || !parsed.userId) return null;
  return parsed;
}

export function stashPendingTxn(transactionId: string): void {
  try {
    sessionStorage.setItem(TXN_KEY, transactionId);
  } catch {
    /* ignore */
  }
}

export function readPendingTxn(): string | null {
  try {
    return sessionStorage.getItem(TXN_KEY);
  } catch {
    return null;
  }
}

export function clearCheckoutPending(): void {
  try {
    sessionStorage.removeItem(TXN_KEY);
    sessionStorage.removeItem(AUTH_KEY);
  } catch {
    /* ignore */
  }
}
