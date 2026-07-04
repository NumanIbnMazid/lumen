import type { SpeechmaticsRegion } from '@lumen/shared-contracts';

export interface SpeechmaticsUsageDay {
  day: string;
  durationSeconds: number;
  jobCount: number;
}

export interface SpeechmaticsUsageReport {
  region: SpeechmaticsRegion;
  since: string;
  until: string;
  totalDurationSeconds: number;
  totalJobCount: number;
  days: SpeechmaticsUsageDay[];
  fetchedAt: number;
}

export interface SpeechmaticsUsageClient {
  fetchUsage(args: { since: string; until: string }): Promise<SpeechmaticsUsageReport>;
}

const REGION_HOST: Record<SpeechmaticsRegion, string> = {
  eu1: 'eu1.asr.api.speechmatics.com',
  eu2: 'eu2.asr.api.speechmatics.com',
  us1: 'us1.asr.api.speechmatics.com',
  us2: 'us2.asr.api.speechmatics.com',
  uk: 'uk.asr.api.speechmatics.com',
  au1: 'au1.asr.api.speechmatics.com',
};

function parseUsageBody(body: unknown): {
  totalDurationSeconds: number;
  totalJobCount: number;
  days: SpeechmaticsUsageDay[];
} {
  const root = body as {
    usage?: Array<{ day?: string; duration_seconds?: number; job_count?: number }>;
    summary?: { duration_seconds?: number; job_count?: number };
  };
  const days: SpeechmaticsUsageDay[] = [];
  let totalDurationSeconds = 0;
  let totalJobCount = 0;
  if (Array.isArray(root.usage)) {
    for (const row of root.usage) {
      const durationSeconds = Number(row.duration_seconds ?? 0);
      const jobCount = Number(row.job_count ?? 0);
      days.push({
        day: String(row.day ?? ''),
        durationSeconds,
        jobCount,
      });
      totalDurationSeconds += durationSeconds;
      totalJobCount += jobCount;
    }
  }
  if (root.summary) {
    totalDurationSeconds = Number(root.summary.duration_seconds ?? totalDurationSeconds);
    totalJobCount = Number(root.summary.job_count ?? totalJobCount);
  }
  return { totalDurationSeconds, totalJobCount, days };
}

export class HttpSpeechmaticsUsageClient implements SpeechmaticsUsageClient {
  constructor(
    private readonly apiKey: string,
    private readonly region: SpeechmaticsRegion = 'eu1'
  ) {}

  async fetchUsage(args: { since: string; until: string }): Promise<SpeechmaticsUsageReport> {
    const host = REGION_HOST[this.region];
    const url = new URL(`https://${host}/v2/usage`);
    url.searchParams.set('since', args.since);
    url.searchParams.set('until', args.until);
    const res = await fetch(url, {
      headers: { Authorization: `Bearer ${this.apiKey}` },
      signal: AbortSignal.timeout(20_000),
    });
    if (!res.ok) {
      const text = await res.text().catch(() => '');
      throw new Error(`speechmatics_usage_http_${res.status}: ${text.slice(0, 200)}`);
    }
    const parsed = parseUsageBody(await res.json());
    return {
      region: this.region,
      since: args.since,
      until: args.until,
      totalDurationSeconds: parsed.totalDurationSeconds,
      totalJobCount: parsed.totalJobCount,
      days: parsed.days,
      fetchedAt: Date.now(),
    };
  }
}

export class FakeSpeechmaticsUsageClient implements SpeechmaticsUsageClient {
  async fetchUsage(args: { since: string; until: string }): Promise<SpeechmaticsUsageReport> {
    return {
      region: 'eu1',
      since: args.since,
      until: args.until,
      totalDurationSeconds: 0,
      totalJobCount: 0,
      days: [],
      fetchedAt: Date.now(),
    };
  }
}

export function formatUsageDate(ms: number): string {
  return new Date(ms).toISOString().slice(0, 10);
}

export function speechmaticsRegionFromEnv(raw: string | undefined): SpeechmaticsRegion {
  const v = (raw ?? 'eu1').trim().toLowerCase();
  if (v === 'eu1' || v === 'eu2' || v === 'us1' || v === 'us2' || v === 'uk' || v === 'au1') {
    return v;
  }
  return 'eu1';
}
