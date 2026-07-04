import type { AccountPaymentMethod } from '@lumen/shared-contracts';

export interface PaddlePortalSession {
  overviewUrl: string;
  updatePaymentUrl: string | null;
  cancelSubscriptionUrl: string | null;
}

export interface PaddleTransactionDetails {
  id: string;
  subscriptionId: string | null;
  customerId: string | null;
  customData: Record<string, string>;
  status: string | null;
}

export interface PaddleSubscriptionDetails {
  id: string;
  customerId: string | null;
  status: string;
  customData: Record<string, string>;
  periodEndMs: number;
}

export interface PaddleBillingApi {
  getTransaction(transactionId: string): Promise<PaddleTransactionDetails | null>;
  getSubscriptionDetails(subscriptionId: string): Promise<PaddleSubscriptionDetails | null>;
  getSubscriptionCustomerId(subscriptionId: string): Promise<string | null>;
  listPaymentMethods(customerId: string): Promise<AccountPaymentMethod[]>;
  createPortalSession(
    customerId: string,
    subscriptionIds?: readonly string[]
  ): Promise<PaddlePortalSession>;
}

export class PaddleApiError extends Error {
  constructor(
    message: string,
    readonly status: number
  ) {
    super(message);
    this.name = 'PaddleApiError';
  }
}

type PaddleListResponse<T> = { data?: T[] };
type PaddleEntityResponse<T> = { data?: T };

type PaddlePaymentMethodRaw = {
  id: string;
  type: string;
  origin?: string;
  saved_at?: string;
  card?: {
    type?: string;
    last4?: string;
    expiry_month?: number;
    expiry_year?: number;
  };
};

type PaddlePortalSessionRaw = {
  urls?: {
    general?: { overview?: string };
    subscriptions?: Array<{
      id?: string;
      update_subscription_payment_method?: string;
      cancel_subscription?: string;
    }>;
  };
};

type PaddleSubscriptionRaw = {
  id?: string;
  customer_id?: string;
  status?: string;
  custom_data?: Record<string, string> | null;
  current_billing_period?: { ends_at?: string };
};

type PaddleTransactionRaw = {
  id?: string;
  subscription_id?: string | null;
  customer_id?: string | null;
  status?: string;
  custom_data?: Record<string, string> | null;
};

export class HttpPaddleBillingApi implements PaddleBillingApi {
  constructor(
    private readonly apiKey: string,
    private readonly environment: 'sandbox' | 'production'
  ) {}

  private baseUrl(): string {
    return this.environment === 'sandbox'
      ? 'https://sandbox-api.paddle.com'
      : 'https://api.paddle.com';
  }

  private async request<T>(path: string, init?: RequestInit): Promise<T> {
    const res = await fetch(`${this.baseUrl()}${path}`, {
      ...init,
      headers: {
        Authorization: `Bearer ${this.apiKey}`,
        'Content-Type': 'application/json',
        ...(init?.headers ?? {}),
      },
    });
    if (!res.ok) {
      const text = await res.text().catch(() => '');
      throw new PaddleApiError(text || `Paddle API ${res.status}`, res.status);
    }
    return res.json() as Promise<T>;
  }

  async getTransaction(transactionId: string): Promise<PaddleTransactionDetails | null> {
    const body = await this.request<PaddleEntityResponse<PaddleTransactionRaw>>(
      `/transactions/${encodeURIComponent(transactionId)}`
    );
    const raw = body.data;
    if (!raw?.id) return null;
    return {
      id: raw.id,
      subscriptionId: raw.subscription_id ?? null,
      customerId: raw.customer_id ?? null,
      customData: normalizeCustomData(raw.custom_data),
      status: raw.status ?? null,
    };
  }

  async getSubscriptionDetails(subscriptionId: string): Promise<PaddleSubscriptionDetails | null> {
    const body = await this.request<PaddleEntityResponse<PaddleSubscriptionRaw>>(
      `/subscriptions/${encodeURIComponent(subscriptionId)}`
    );
    const raw = body.data;
    if (!raw?.id) return null;
    const periodEnd = raw.current_billing_period?.ends_at
      ? Date.parse(raw.current_billing_period.ends_at)
      : Date.now();
    return {
      id: raw.id,
      customerId: raw.customer_id ?? null,
      status: raw.status ?? 'active',
      customData: normalizeCustomData(raw.custom_data),
      periodEndMs: Number.isFinite(periodEnd) ? periodEnd : Date.now(),
    };
  }

  async getSubscriptionCustomerId(subscriptionId: string): Promise<string | null> {
    const details = await this.getSubscriptionDetails(subscriptionId);
    return details?.customerId ?? null;
  }

  async listPaymentMethods(customerId: string): Promise<AccountPaymentMethod[]> {
    const body = await this.request<PaddleListResponse<PaddlePaymentMethodRaw>>(
      `/customers/${encodeURIComponent(customerId)}/payment-methods`
    );
    return (body.data ?? []).map(mapPaymentMethod);
  }

  async createPortalSession(
    customerId: string,
    subscriptionIds: readonly string[] = []
  ): Promise<PaddlePortalSession> {
    const body = await this.request<PaddleEntityResponse<PaddlePortalSessionRaw>>(
      `/customers/${encodeURIComponent(customerId)}/portal-sessions`,
      {
        method: 'POST',
        body: JSON.stringify(
          subscriptionIds.length > 0 ? { subscription_ids: [...subscriptionIds] } : {}
        ),
      }
    );
    const urls = body.data?.urls;
    const overview = urls?.general?.overview;
    if (!overview) throw new PaddleApiError('Portal session missing overview URL', 502);
    const subLinks = urls?.subscriptions?.[0];
    return {
      overviewUrl: overview,
      updatePaymentUrl: subLinks?.update_subscription_payment_method ?? null,
      cancelSubscriptionUrl: subLinks?.cancel_subscription ?? null,
    };
  }
}

function normalizeCustomData(
  raw: Record<string, string> | null | undefined
): Record<string, string> {
  if (!raw || typeof raw !== 'object') return {};
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(raw)) {
    if (typeof v === 'string') out[k] = v;
  }
  return out;
}

function mapPaymentMethod(raw: PaddlePaymentMethodRaw): AccountPaymentMethod {
  return {
    id: raw.id,
    type: raw.type,
    cardBrand: raw.card?.type ?? null,
    last4: raw.card?.last4 ?? null,
    expiryMonth: raw.card?.expiry_month ?? null,
    expiryYear: raw.card?.expiry_year ?? null,
    savedAt: raw.saved_at ? Date.parse(raw.saved_at) : null,
  };
}

/** No-op Paddle client when server API key is absent (local dev). */
export class NullPaddleBillingApi implements PaddleBillingApi {
  async getTransaction(): Promise<PaddleTransactionDetails | null> {
    return null;
  }
  async getSubscriptionDetails(): Promise<PaddleSubscriptionDetails | null> {
    return null;
  }
  async getSubscriptionCustomerId(): Promise<string | null> {
    return null;
  }
  async listPaymentMethods(): Promise<AccountPaymentMethod[]> {
    return [];
  }
  async createPortalSession(): Promise<PaddlePortalSession> {
    throw new PaddleApiError('Paddle server API key not configured', 503);
  }
}

export function createPaddleBillingApi(args: {
  apiKey: string | null;
  environment: 'sandbox' | 'production';
}): PaddleBillingApi {
  if (!args.apiKey) return new NullPaddleBillingApi();
  return new HttpPaddleBillingApi(args.apiKey, args.environment);
}
