import type { SpeechmaticsRegion } from '@lumen/shared-contracts';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  type BatchTranscribeRequest,
  FakeBatchTranscriber,
  HttpSpeechmaticsBatchTranscriber,
} from './batch.js';

/**
 * Regression suite for the batch transcription path.
 *
 * This path is the safety net for live-capture failure: it backs both the automatic
 * post-meeting batch run and the user-facing "Transcribe from saved audio" recovery
 * control. It shipped with **zero** test coverage and a defect that made every real
 * submit fail with
 *   `422 {"code":602,"message":"config in formData is required"}`
 * because `config` was attached as a Blob and therefore serialized as a *file* part.
 *
 * The tests below assert on the **serialized multipart wire bytes**, not on
 * `FormData.get()`. `FormData.get()` returns the value either way, so an assertion at
 * that level passes on the broken code — which is precisely why unit-green never caught
 * this. Only the wire representation distinguishes a field from a file.
 */

const KEY = 'test-key-not-a-real-credential';

function req(overrides: Partial<BatchTranscribeRequest> = {}): BatchTranscribeRequest {
  return {
    meetingId: 'meeting-1',
    durationSeconds: 12,
    accuracy: 'enhanced',
    language: 'en',
    fallbackLanguage: 'en',
    region: 'eu1' as SpeechmaticsRegion,
    audio: new Uint8Array([0x52, 0x49, 0x46, 0x46, 0x00, 0x01, 0x02, 0x03]),
    ...overrides,
  };
}

interface WirePart {
  name: string;
  filename: string | null;
  contentType: string | null;
  body: string;
  /** True when the part carries a `filename=` parameter, i.e. it is a file part. */
  isFilePart: boolean;
}

/**
 * Serialize a FormData exactly as the runtime would put it on the socket, then split it
 * back into parts. `new Response(form)` is what `fetch(url, { body: form })` does
 * internally, so this is the real encoding and not a re-implementation of it.
 */
async function wireParts(form: FormData): Promise<WirePart[]> {
  const res = new Response(form);
  const contentType = res.headers.get('content-type') ?? '';
  const boundaryMatch = /boundary=(?:"([^"]+)"|([^;]+))/i.exec(contentType);
  const boundary = boundaryMatch?.[1] ?? boundaryMatch?.[2];
  if (!boundary) throw new Error(`no multipart boundary in content-type: ${contentType}`);
  const raw = await res.text();

  return raw
    .split(`--${boundary}`)
    .map((chunk) => chunk.replace(/^\r\n/, '').replace(/\r\n$/, ''))
    .filter((chunk) => chunk.length > 0 && chunk !== '--')
    .map((chunk) => {
      const separator = chunk.indexOf('\r\n\r\n');
      const headerBlock = separator === -1 ? chunk : chunk.slice(0, separator);
      const body = separator === -1 ? '' : chunk.slice(separator + 4);
      const disposition = /content-disposition:([^\r\n]*)/i.exec(headerBlock)?.[1] ?? '';
      const partType = /content-type:\s*([^\r\n]*)/i.exec(headerBlock)?.[1]?.trim() ?? null;
      const name = /\bname="([^"]*)"/i.exec(disposition)?.[1] ?? '';
      const filenameMatch = /\bfilename="([^"]*)"/i.exec(disposition);
      return {
        name,
        filename: filenameMatch?.[1] ?? null,
        contentType: partType,
        body,
        isFilePart: filenameMatch !== null,
      };
    });
}

/** Reads the FormData handed to the Nth `fetch` call. */
function formOf(fetchMock: ReturnType<typeof vi.fn>, call = 0): FormData {
  const body = fetchMock.mock.calls[call]?.[1]?.body;
  if (!(body instanceof FormData)) throw new Error('expected a FormData request body');
  return body;
}

function jsonResponse(value: unknown, status = 200): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

/**
 * Stands in for the real Speechmatics submit endpoint, reproducing the one validation
 * rule that broke production: `config` is read out of the non-file fields, so a file
 * part named `config` is invisible to it and the job is rejected 422/602.
 *
 * Verified against the live API on 2026-07-29 — see the ticket for the transcript of
 * both the failing and the passing real request.
 */
async function speechmaticsSubmitLike(form: FormData): Promise<Response> {
  const parts = await wireParts(form);
  const configField = parts.find((p) => p.name === 'config' && !p.isFilePart);
  if (!configField) {
    return jsonResponse({ code: 602, error: 'config in formData is required' }, 422);
  }
  const dataFile = parts.find((p) => p.name === 'data_file' && p.isFilePart);
  if (!dataFile) {
    return jsonResponse({ code: 602, error: 'data_file in formData is required' }, 422);
  }
  try {
    JSON.parse(configField.body);
  } catch {
    return jsonResponse({ code: 603, error: 'config is not valid JSON' }, 422);
  }
  return jsonResponse({ id: 'job-abc' }, 201);
}

/**
 * Installs a fetch stub that walks submit -> poll -> transcript in order.
 *
 * `strictSubmit` chooses what the submit endpoint does with a malformed body:
 *  - `false` (default) — accept anything. Use this for tests that assert on the
 *    *content* of the request. A strict stub would make `transcribe()` reject, so the
 *    test would fail on a thrown promise and never reach its own assertion — it would
 *    still be red on a regression, but it would report the wrong reason, and every such
 *    test would cascade off one root cause. An earlier revision of this file did exactly
 *    that and inflated a "21 of 30 tests red" mutation score whose honest value was 2.
 *  - `true` — reproduce the vendor's real validation. Used by the dedicated test that
 *    proves a malformed body is rejected end to end.
 */
function stubHappyPath(options: { pollStatuses?: string[]; strictSubmit?: boolean } = {}) {
  const pollStatuses = options.pollStatuses ?? ['done'];
  let pollIndex = 0;
  const fetchMock = vi.fn(async (url: string | URL, init?: RequestInit) => {
    const href = String(url);
    if (init?.method === 'POST') {
      return options.strictSubmit
        ? speechmaticsSubmitLike(init.body as FormData)
        : jsonResponse({ id: 'job-abc' }, 201);
    }
    if (href.includes('/transcript')) {
      return jsonResponse({ results: [{ alternatives: [{ content: 'hello' }] }] });
    }
    const status = pollStatuses[Math.min(pollIndex, pollStatuses.length - 1)];
    pollIndex += 1;
    return jsonResponse({ job: { status } });
  });
  vi.stubGlobal('fetch', fetchMock);
  return fetchMock;
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('HttpSpeechmaticsBatchTranscriber multipart encoding', () => {
  it('sends `config` as a plain form field, NOT as a file part (the 422/602 regression)', async () => {
    const fetchMock = stubHappyPath();
    await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req());

    const parts = await wireParts(formOf(fetchMock));
    const config = parts.find((p) => p.name === 'config');
    expect(config, 'no `config` part was sent at all').toBeDefined();
    // This is the assertion that fails on the shipped defect: a Blob value produces
    // `filename="blob"` and Speechmatics answers 422 code 602.
    expect(config?.isFilePart).toBe(false);
    expect(config?.filename).toBeNull();
  });

  it('sends `data_file` as a file part with a filename', async () => {
    const fetchMock = stubHappyPath();
    await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req());

    const parts = await wireParts(formOf(fetchMock));
    const dataFile = parts.find((p) => p.name === 'data_file');
    expect(dataFile?.isFilePart).toBe(true);
    expect(dataFile?.filename).toBe('session.wav');
    expect(dataFile?.contentType).toBe('audio/wav');
  });

  it('submits exactly the two parts Speechmatics expects, in the documented order', async () => {
    const fetchMock = stubHappyPath();
    await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req());

    const parts = await wireParts(formOf(fetchMock));
    expect(parts.map((p) => p.name)).toEqual(['config', 'data_file']);
  });

  it('carries the audio bytes through unmodified', async () => {
    const fetchMock = stubHappyPath();
    const audio = new Uint8Array([0x52, 0x49, 0x46, 0x46, 0xff, 0x00, 0x7f]);
    await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req({ audio }));

    const form = formOf(fetchMock);
    const file = form.get('data_file');
    expect(file).toBeInstanceOf(Blob);
    const bytes = new Uint8Array(await (file as Blob).arrayBuffer());
    expect(Array.from(bytes)).toEqual(Array.from(audio));
  });

  it('is rejected 422/602 by a Speechmatics-like server when `config` is a file part', async () => {
    // Proves the fake server actually discriminates — otherwise the regression test above
    // would pass against a permissive stub and tell us nothing.
    const broken = new FormData();
    broken.set('config', new Blob([JSON.stringify({ type: 'transcription' })]));
    broken.set('data_file', new Blob([new Uint8Array([1, 2])]), 'session.wav');

    const res = await speechmaticsSubmitLike(broken);
    expect(res.status).toBe(422);
    await expect(res.json()).resolves.toMatchObject({ code: 602 });
  });

  it('survives a submit endpoint that enforces the vendor’s real validation', async () => {
    // End-to-end counterpart to the assertion-level tests above: with the strict stub,
    // a malformed body makes the whole call reject. This is the ONE test that should go
    // red by throwing; the others must go red at their own assertions so a regression
    // reports the reason rather than a cascade.
    stubHappyPath({ strictSubmit: true });
    await expect(
      new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req())
    ).resolves.toMatchObject({ jobId: 'job-abc' });
  });
});

describe('HttpSpeechmaticsBatchTranscriber job config', () => {
  async function configOf(request: BatchTranscribeRequest): Promise<Record<string, unknown>> {
    const fetchMock = stubHappyPath();
    await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(request);
    const parts = await wireParts(formOf(fetchMock));
    const raw = parts.find((p) => p.name === 'config')?.body ?? '';
    return JSON.parse(raw) as Record<string, unknown>;
  }

  it('requests speaker diarization on an explicit language', async () => {
    expect(await configOf(req({ language: 'en', accuracy: 'enhanced' }))).toEqual({
      type: 'transcription',
      transcription_config: {
        language: 'en',
        operating_point: 'enhanced',
        diarization: 'speaker',
      },
    });
  });

  it('maps accuracy `standard` to the standard operating point', async () => {
    const config = await configOf(req({ accuracy: 'standard' }));
    expect((config.transcription_config as Record<string, unknown>).operating_point).toBe(
      'standard'
    );
  });

  it('asks for language identification when the language is auto', async () => {
    expect(await configOf(req({ language: 'auto', fallbackLanguage: 'bn' }))).toEqual({
      type: 'transcription',
      transcription_config: {
        language: 'auto',
        operating_point: 'enhanced',
        diarization: 'speaker',
      },
      language_identification_config: {
        low_confidence_action: 'allow',
      },
    });
  });

  it.each(['bn', 'zh', 'en', 'auto', '', '  '])(
    'never sends `default_language`, whatever the fallback is (%s)',
    async (fallbackLanguage) => {
      // Verified against the live API: the vendor supports a NARROWER language set for
      // identification than for transcription and 400s on the rest —
      //   `default_language: "bn"` -> 400 "not supported for language identification"
      //   `language: "bn"` transcription -> 201
      // Both language pickers offer Bengali, so every managed batch job for a Bengali
      // user failed outright. Omitting the field is accepted (verified 201).
      //
      // An earlier revision of THIS FILE asserted `default_language: 'bn'` was correct
      // and was green — a test certifying a value the vendor rejects. That is the exact
      // "coverage of the fake, not of the integration" failure LUM-0153 was written to
      // cure, so the rule is now asserted over the whole input range rather than at one
      // convenient point.
      const config = await configOf(req({ language: 'auto', fallbackLanguage }));
      const lid = config.language_identification_config as Record<string, unknown>;
      expect(lid).toBeDefined();
      expect(lid).not.toHaveProperty('default_language');
      expect(Object.keys(lid)).toEqual(['low_confidence_action']);
    }
  );

  it('treats a blank language as auto', async () => {
    const config = await configOf(req({ language: '   ' }));
    expect((config.transcription_config as Record<string, unknown>).language).toBe('auto');
  });

  it('maps `zh` to the tag the vendor actually accepts', async () => {
    // Live-verified: `zh` -> 400 "Languagepack 'zh' is not supported"; `cmn` -> 201.
    // Both pickers offer `zh` (`Settings.tsx:1200`, `RecordingInputControls.tsx:60`),
    // so an unmapped `zh` is a hard failure for every Chinese user.
    const config = await configOf(req({ language: 'zh' }));
    expect((config.transcription_config as Record<string, unknown>).language).toBe('cmn');
  });

  it('passes through a language the vendor accepts verbatim', async () => {
    const config = await configOf(req({ language: 'bn' }));
    expect((config.transcription_config as Record<string, unknown>).language).toBe('bn');
  });

  it('lower-cases a language tag so `EN` and `en` reach the vendor identically', async () => {
    const config = await configOf(req({ language: 'ZH' }));
    expect((config.transcription_config as Record<string, unknown>).language).toBe('cmn');
  });

  it('is valid JSON on the wire, so the server can parse it', async () => {
    const fetchMock = stubHappyPath();
    await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req());
    const parts = await wireParts(formOf(fetchMock));
    expect(() => JSON.parse(parts.find((p) => p.name === 'config')?.body ?? '')).not.toThrow();
  });
});

describe('HttpSpeechmaticsBatchTranscriber request routing', () => {
  it.each([
    ['eu1', 'https://eu1.asr.api.speechmatics.com/v2'],
    ['us1', 'https://us1.asr.api.speechmatics.com/v2'],
    ['au1', 'https://au1.asr.api.speechmatics.com/v2'],
  ])('targets the %s regional endpoint', async (region, base) => {
    const fetchMock = stubHappyPath();
    await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(
      req({ region: region as SpeechmaticsRegion })
    );
    expect(String(fetchMock.mock.calls[0]?.[0])).toBe(`${base}/jobs`);
  });

  it('authorizes every request and never puts the key in the body or the url', async () => {
    const fetchMock = stubHappyPath();
    await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req());

    expect(fetchMock.mock.calls.length).toBeGreaterThanOrEqual(3);
    for (const [url, init] of fetchMock.mock.calls) {
      const headers = (init?.headers ?? {}) as Record<string, string>;
      expect(headers.Authorization).toBe(`Bearer ${KEY}`);
      expect(String(url)).not.toContain(KEY);
    }
    const parts = await wireParts(formOf(fetchMock));
    for (const part of parts) expect(part.body).not.toContain(KEY);
  });

  it('url-encodes the job id when polling and fetching the transcript', async () => {
    const fetchMock = vi.fn(async (url: string | URL, init?: RequestInit) => {
      if (init?.method === 'POST') return jsonResponse({ id: 'job/with spaces' }, 201);
      if (String(url).includes('/transcript')) return jsonResponse({ results: [] });
      return jsonResponse({ job: { status: 'done' } });
    });
    vi.stubGlobal('fetch', fetchMock);

    await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req());
    expect(String(fetchMock.mock.calls[1]?.[0])).toContain('job%2Fwith%20spaces');
    expect(String(fetchMock.mock.calls[2]?.[0])).toContain('job%2Fwith%20spaces');
  });

  it('asks for the json-v2 transcript format', async () => {
    const fetchMock = stubHappyPath();
    await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req());
    expect(String(fetchMock.mock.calls[2]?.[0])).toContain('format=json-v2');
  });
});

describe('HttpSpeechmaticsBatchTranscriber lifecycle', () => {
  it('returns the job id and transcript on the happy path', async () => {
    stubHappyPath();
    const result = await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req());
    expect(result.jobId).toBe('job-abc');
    expect(result.transcript).toEqual({ results: [{ alternatives: [{ content: 'hello' }] }] });
  });

  it('polls until the job leaves the running state', async () => {
    vi.useFakeTimers();
    try {
      const fetchMock = stubHappyPath({ pollStatuses: ['running', 'running', 'done'] });
      let settled = false;
      const pending = new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req()).finally(() => {
        settled = true;
      });
      // The sleep timers are created *after* awaited fetches resolve, so a single
      // runAllTimersAsync() would return before any of them exists. Step the clock
      // instead, flushing microtasks between steps.
      for (let step = 0; step < 20 && !settled; step += 1) {
        await vi.advanceTimersByTimeAsync(1_000);
      }
      await pending;

      const pollCalls = fetchMock.mock.calls.filter(
        ([url, init]) => init?.method !== 'POST' && !String(url).includes('/transcript')
      );
      expect(pollCalls.length).toBe(3);
    } finally {
      vi.useRealTimers();
    }
  });

  it.each(['done', 'completed', 'finished'])('accepts terminal status %s', async (status) => {
    stubHappyPath({ pollStatuses: [status] });
    await expect(new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req())).resolves.toBeTruthy();
  });
});

describe('HttpSpeechmaticsBatchTranscriber failure reporting', () => {
  it('refuses to submit empty audio without calling the vendor', async () => {
    const fetchMock = vi.fn();
    vi.stubGlobal('fetch', fetchMock);
    await expect(
      new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req({ audio: new Uint8Array() }))
    ).rejects.toThrow(/batch audio is empty/);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it('surfaces the vendor status AND body when the submit is rejected', async () => {
    // The 602 diagnosis was only possible because the body was preserved. Keep it so.
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse({ code: 602, error: 'config in formData is required' }, 422))
    );
    await expect(new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req())).rejects.toThrow(
      /Speechmatics batch submit failed: 422 .*602.*config in formData is required/
    );
  });

  it('fails loudly when the submit response carries no job id', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse({}, 201))
    );
    await expect(new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req())).rejects.toThrow(
      /missing job id/
    );
  });

  it('fails when polling errors', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async (_url: string | URL, init?: RequestInit) =>
        init?.method === 'POST'
          ? jsonResponse({ id: 'job-abc' }, 201)
          : new Response('', { status: 503 })
      )
    );
    await expect(new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req())).rejects.toThrow(
      /batch poll failed: 503/
    );
  });

  it.each(['failed', 'rejected'])('fails when the vendor reports job status %s', async (status) => {
    stubHappyPath({ pollStatuses: [status] });
    await expect(new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req())).rejects.toThrow(
      new RegExp(`batch job failed: ${status}`)
    );
  });

  it('surfaces the status and body when the transcript fetch fails', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async (url: string | URL, init?: RequestInit) => {
        if (init?.method === 'POST') return jsonResponse({ id: 'job-abc' }, 201);
        if (String(url).includes('/transcript')) return new Response('gone', { status: 404 });
        return jsonResponse({ job: { status: 'done' } });
      })
    );
    await expect(new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req())).rejects.toThrow(
      /transcript fetch failed: 404 gone/
    );
  });
});

describe('FakeBatchTranscriber', () => {
  it('produces a distinct job id per call so tests can tell submissions apart', async () => {
    const fake = new FakeBatchTranscriber();
    const first = await fake.transcribe(req());
    const second = await fake.transcribe(req());
    expect(first.jobId).not.toBe(second.jobId);
    expect(fake.calls).toBe(2);
  });

  it('echoes the fallback language and a non-zero end time', async () => {
    const fake = new FakeBatchTranscriber();
    const result = await fake.transcribe(req({ fallbackLanguage: 'bn', durationSeconds: 0 }));
    const transcript = result.transcript as {
      results: { alternatives: Record<string, unknown>[] }[];
    };
    const alternative = transcript.results[0]?.alternatives[0];
    expect(alternative?.language).toBe('bn');
    expect(alternative?.end_time).toBe(1);
  });
});
