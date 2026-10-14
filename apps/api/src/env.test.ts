import { describe, expect, it } from 'vitest';
import { loadEnv } from './env.js';

describe('loadEnv — language auto-detect opt-in (LUM-0051)', () => {
  // OFF by default matters: the Speechmatics LID adapter runs a full transcription
  // job, so a default-on flag would silently double-transcribe every `auto` request
  // (real cost). Only an explicit 1/true enables it.
  it('defaults languageDetectEnabled to false', () => {
    expect(loadEnv({} as NodeJS.ProcessEnv).languageDetectEnabled).toBe(false);
  });

  it('enables only on an explicit "1" or "true"', () => {
    expect(loadEnv({ LUMEN_LANGUAGE_DETECT: '1' } as NodeJS.ProcessEnv).languageDetectEnabled).toBe(
      true
    );
    expect(
      loadEnv({ LUMEN_LANGUAGE_DETECT: 'true' } as NodeJS.ProcessEnv).languageDetectEnabled
    ).toBe(true);
  });

  it('treats any other value (incl. "0", "false", "yes") as off', () => {
    for (const v of ['0', 'false', 'yes', 'on', '']) {
      expect(loadEnv({ LUMEN_LANGUAGE_DETECT: v } as NodeJS.ProcessEnv).languageDetectEnabled).toBe(
        false
      );
    }
  });
});

describe('loadEnv — local browser CORS defaults (LUM-0105)', () => {
  it('allows both localhost and 127.0.0.1 dashboard origins by default', () => {
    expect(loadEnv({} as NodeJS.ProcessEnv).corsOrigins).toContain('http://localhost:1440');
    expect(loadEnv({} as NodeJS.ProcessEnv).corsOrigins).toContain('http://127.0.0.1:1440');
  });
});

describe('loadEnv, the Soniox key (LUM-0337 review)', () => {
  // The relay now sends this key in an HTTP header. Node refuses a header
  // value with a line break, so a key read with a trailing newline would stop
  // every relayed Soniox session before it starts.
  it('trims the Soniox key and treats a blank one as unset', () => {
    expect(
      loadEnv({ LUMEN_SONIOX_API_KEY: 'synthetic-soniox-key\n' } as NodeJS.ProcessEnv).sonioxApiKey
    ).toBe('synthetic-soniox-key');
    expect(loadEnv({ LUMEN_SONIOX_API_KEY: '  \n' } as NodeJS.ProcessEnv).sonioxApiKey).toBeNull();
  });
});
