import { describe, expect, it } from 'vitest';
import { parsePostgresPoolConfig } from './connection-url.js';

describe('parsePostgresPoolConfig', () => {
  it('parses passwords with $ and literal % without throwing', () => {
    const cfg = parsePostgresPoolConfig(
      'postgresql://postgres:$Kp7PBu5s8%B4K9@db.example.supabase.co:5432/postgres'
    );
    expect(cfg.user).toBe('postgres');
    expect(cfg.password).toBe('$Kp7PBu5s8%B4K9');
    expect(cfg.host).toBe('db.example.supabase.co');
    expect(cfg.port).toBe(5432);
    expect(cfg.database).toBe('postgres');
  });

  it('decodes properly percent-encoded credentials', () => {
    const cfg = parsePostgresPoolConfig(
      'postgresql://user%40domain:p%40ss%25word@localhost:5432/mydb'
    );
    expect(cfg.user).toBe('user@domain');
    expect(cfg.password).toBe('p@ss%word');
  });

  it('falls back to raw password when percent escapes are invalid', () => {
    const cfg = parsePostgresPoolConfig('postgresql://postgres:plain%ZZ@host:5432/postgres');
    expect(cfg.password).toBe('plain%ZZ');
  });

  it('maps sslmode=require to ssl config', () => {
    const cfg = parsePostgresPoolConfig(
      'postgresql://postgres:secret@host.example.com:5432/postgres?sslmode=require'
    );
    expect(cfg.ssl).toEqual({ rejectUnauthorized: false });
  });

  it('enables ssl for supabase.co hosts by default', () => {
    const cfg = parsePostgresPoolConfig(
      'postgresql://postgres:secret@db.example.supabase.co:5432/postgres'
    );
    expect(cfg.ssl).toEqual({ rejectUnauthorized: false });
  });
});
