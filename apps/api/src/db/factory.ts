import type { ApiEnv } from '../env.js';
import { InMemoryStore } from './memory.js';
import type { ControlPlaneStore } from './port.js';
import { PostgresStore } from './postgres.js';

export type StoreBackend = 'postgres' | 'memory';

export interface ControlPlaneStoreHandle {
  store: ControlPlaneStore;
  backend: StoreBackend;
}

export async function createControlPlaneStore(env: ApiEnv): Promise<ControlPlaneStoreHandle> {
  if (!env.databaseUrl) {
    return { store: new InMemoryStore(), backend: 'memory' };
  }

  try {
    const store = await PostgresStore.connect(env.databaseUrl);
    return { store, backend: 'postgres' };
  } catch (err) {
    if (process.env.NODE_ENV === 'production') throw err;
    const message = err instanceof Error ? err.message : String(err);
    console.warn(
      `[lumen-api] could not connect to postgres (${message}); using in-memory store for local dev`
    );
    if (
      err &&
      typeof err === 'object' &&
      'code' in err &&
      err.code === 'ENOTFOUND' &&
      env.databaseUrl.includes('db.') &&
      env.databaseUrl.includes('.supabase.co')
    ) {
      console.warn(
        '[lumen-api] hint: do not build db.<ref>.supabase.co from LUMEN_SUPABASE_URL — copy the URI from Supabase Dashboard → Database → Connection string (Session pooler, port 5432 or 6543). Direct db.* hosts are often IPv6-only and fail locally.'
      );
    }
    return { store: new InMemoryStore(), backend: 'memory' };
  }
}
