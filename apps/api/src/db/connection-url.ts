import type pg from 'pg';

/**
 * Parse a postgres URL into Pool config without throwing on literal `%` or `$`
 * in passwords (common in Supabase-generated credentials). node-postgres parses
 * connection strings with decodeURIComponent, which throws URIError on invalid
 * percent-escapes.
 */
export function parsePostgresPoolConfig(raw: string): pg.PoolConfig {
  const trimmed = raw.trim();
  const scheme = trimmed.match(/^postgres(?:ql)?:\/\//i);
  if (!scheme) {
    throw new Error('Invalid postgres connection URL scheme');
  }

  let rest = trimmed.slice(scheme[0].length);
  let database = 'postgres';
  let queryString = '';

  const slash = rest.indexOf('/');
  if (slash >= 0) {
    const dbPart = rest.slice(slash + 1);
    const q = dbPart.indexOf('?');
    if (q >= 0) {
      database = safePercentDecode(dbPart.slice(0, q));
      queryString = dbPart.slice(q + 1);
    } else if (dbPart.length > 0) {
      database = safePercentDecode(dbPart);
    }
    rest = rest.slice(0, slash);
  }

  const at = rest.lastIndexOf('@');
  let user = 'postgres';
  let password = '';
  let hostPart = rest;
  if (at >= 0) {
    const creds = rest.slice(0, at);
    hostPart = rest.slice(at + 1);
    const colon = creds.indexOf(':');
    if (colon >= 0) {
      user = safePercentDecode(creds.slice(0, colon)) || 'postgres';
      password = safePercentDecode(creds.slice(colon + 1));
    } else {
      user = safePercentDecode(creds) || 'postgres';
    }
  }

  let host = hostPart;
  let port = 5432;
  if (hostPart.startsWith('[')) {
    const end = hostPart.indexOf(']');
    if (end >= 0) {
      host = hostPart.slice(0, end + 1);
      const portPart = hostPart.slice(end + 1);
      if (portPart.startsWith(':')) {
        port = Number.parseInt(portPart.slice(1), 10) || 5432;
      }
    }
  } else {
    const colon = hostPart.lastIndexOf(':');
    if (colon >= 0) {
      const portStr = hostPart.slice(colon + 1);
      if (/^\d+$/.test(portStr)) {
        port = Number.parseInt(portStr, 10);
        host = hostPart.slice(0, colon);
      }
    }
  }

  const config: pg.PoolConfig = { user, password, host, port, database };

  if (queryString) {
    applyQueryParams(config, queryString);
  }

  // Supabase direct DB hostnames require TLS; pooler URLs usually include ?sslmode=.
  if (!config.ssl && typeof config.host === 'string' && config.host.endsWith('.supabase.co')) {
    config.ssl = { rejectUnauthorized: false };
  }

  return config;
}

function safePercentDecode(value: string): string {
  if (!value.includes('%')) return value;
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function applyQueryParams(config: pg.PoolConfig, queryString: string): void {
  const params = new URLSearchParams(queryString);
  const sslmode = params.get('sslmode');
  if (sslmode === 'require') {
    config.ssl = { rejectUnauthorized: false };
  } else if (sslmode === 'verify-ca' || sslmode === 'verify-full') {
    config.ssl = { rejectUnauthorized: true };
  }
}
