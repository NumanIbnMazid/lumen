import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { InMemoryStore } from './memory.js';
import { STALE_LIVE_SESSION_TTL_MS } from './port.js';

// Live-session concurrency slots must self-heal: an ungraceful desktop exit
// (crash / force-quit / dropped network) never sends /session/close, so a slot
// held by a dead session would otherwise block the account forever with
// `concurrency_limit`. Liveness is tracked by a heartbeat; a session with no
// heartbeat within the TTL is reaped before the count is enforced.
describe('live-session staleness reaping (InMemoryStore)', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-07-09T00:00:00Z'));
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('drops a session with no heartbeat past the TTL from the active count', async () => {
    const store = new InMemoryStore();
    await store.openSession('u1', 's1');
    expect(await store.getActiveSessionCount('u1')).toBe(1);
    vi.advanceTimersByTime(STALE_LIVE_SESSION_TTL_MS + 1);
    expect(await store.getActiveSessionCount('u1')).toBe(0);
  });

  it('getActiveSessionCounts matches the single query per user, in one call (LUM-0013)', async () => {
    const store = new InMemoryStore();
    await store.openSession('u1', 's1');
    await store.openSession('u1', 's2');
    await store.openSession('u2', 's1');
    // Stale sessions are reaped just like the single-user path.
    await store.openSession('u3', 'orphan');
    vi.advanceTimersByTime(STALE_LIVE_SESSION_TTL_MS + 1);
    await store.openSession('u1', 's3'); // fresh again after the advance

    const counts = await store.getActiveSessionCounts(['u1', 'u2', 'u3', 'u-none']);
    expect(counts.get('u1')).toBe(await store.getActiveSessionCount('u1')); // only the fresh one
    expect(counts.get('u2')).toBeUndefined(); // went stale → absent (caller defaults 0)
    expect(counts.get('u3')).toBeUndefined(); // orphan reaped
    expect(counts.get('u-none')).toBeUndefined(); // never had a session
  });

  it('unblocks a limit-1 account once the orphaned session goes stale', async () => {
    const store = new InMemoryStore();
    // A dead session holds the only slot.
    await store.openSession('u1', 'orphan');
    expect(await store.tryOpenSession('u1', 'fresh', 1)).toBeNull();
    // No heartbeat arrives; the orphan expires and the new session gets in.
    vi.advanceTimersByTime(STALE_LIVE_SESSION_TTL_MS + 1);
    expect(await store.tryOpenSession('u1', 'fresh', 1)).toEqual({
      state: 'opened',
      generation: expect.any(String),
    });
    // And the orphan is gone — the account is not double-counted.
    expect(await store.getActiveSessionCount('u1')).toBe(1);
  });

  it('keeps a heartbeating session alive across the TTL', async () => {
    const store = new InMemoryStore();
    await store.openSession('u1', 's1');
    // Beat every half-TTL — the session must never be reaped.
    for (let i = 0; i < 5; i += 1) {
      vi.advanceTimersByTime(STALE_LIVE_SESSION_TTL_MS / 2);
      await store.bumpSession('u1', 's1');
    }
    expect(await store.getActiveSessionCount('u1')).toBe(1);
    // A second session is still correctly blocked at limit 1.
    expect(await store.tryOpenSession('u1', 's2', 1)).toBeNull();
  });

  it('treats a re-mint for the same session as a heartbeat (reconnect)', async () => {
    const store = new InMemoryStore();
    expect(await store.tryOpenSession('u1', 's1', 1)).toEqual({
      state: 'opened',
      generation: expect.any(String),
    });
    vi.advanceTimersByTime(STALE_LIVE_SESSION_TTL_MS - 1);
    // Reconnect re-mints the same sessionId: idempotent AND refreshes liveness.
    expect(await store.tryOpenSession('u1', 's1', 1)).toEqual({
      state: 'refreshed',
      generation: expect.any(String),
      vendor: null,
    });
    vi.advanceTimersByTime(STALE_LIVE_SESSION_TTL_MS - 1);
    expect(await store.getActiveSessionCount('u1')).toBe(1);
  });

  it('bumpSession is a no-op for an unknown or closed session', async () => {
    const store = new InMemoryStore();
    await store.bumpSession('u1', 'nope'); // must not create a slot
    expect(await store.getActiveSessionCount('u1')).toBe(0);
  });

  it('binds the first processor once and returns it on every refresh', async () => {
    const store = new InMemoryStore();
    const opened = await store.tryOpenSession('u1', 's1', 1);
    expect(opened).toEqual({ state: 'opened', generation: expect.any(String) });
    if (!opened || opened.state !== 'opened') throw new Error('reservation missing');
    expect(await store.finalizeSessionGrant('u1', 's1', opened.generation, 'speechmatics')).toBe(
      'speechmatics'
    );
    expect(await store.finalizeSessionGrant('u1', 's1', opened.generation, 'soniox')).toBe(
      'speechmatics'
    );
    expect(await store.tryOpenSession('u1', 's1', 1)).toEqual({
      state: 'refreshed',
      generation: opened.generation,
      vendor: 'speechmatics',
    });
  });

  it('does not finalize or close a newer lifecycle through a stale generation', async () => {
    const store = new InMemoryStore();
    const first = await store.tryOpenSession('u1', 's1', 1);
    if (!first || first.state !== 'opened') throw new Error('first reservation missing');
    await store.closeSession('u1', 's1');
    const second = await store.tryOpenSession('u1', 's1', 1);
    if (!second || second.state !== 'opened') throw new Error('second reservation missing');

    expect(
      await store.finalizeSessionGrant('u1', 's1', first.generation, 'speechmatics')
    ).toBeNull();
    await store.closeSessionGeneration('u1', 's1', first.generation);
    expect(await store.getActiveSessionCount('u1')).toBe(1);
    expect(await store.finalizeSessionGrant('u1', 's1', second.generation, 'soniox')).toBe(
      'soniox'
    );
  });

  it('starts the heartbeat lease when a grant finalizes, not when reservation begins', async () => {
    const store = new InMemoryStore();
    const opened = await store.tryOpenSession('u1', 'slow-mint', 1);
    if (!opened || opened.state !== 'opened') throw new Error('reservation missing');
    vi.advanceTimersByTime(STALE_LIVE_SESSION_TTL_MS - 1);
    expect(
      await store.finalizeSessionGrant('u1', 'slow-mint', opened.generation, 'speechmatics')
    ).toBe('speechmatics');

    vi.advanceTimersByTime(2);
    expect(await store.getActiveSessionCount('u1')).toBe(1);
    vi.advanceTimersByTime(STALE_LIVE_SESSION_TTL_MS);
    expect(await store.getActiveSessionCount('u1')).toBe(0);
  });
});
