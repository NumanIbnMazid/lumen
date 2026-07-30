import { defaultRoutingPolicy } from '@lumen/ai-providers';
import type { VendorRoutingPolicy } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { InMemoryStore } from './memory.js';

const NOW = 1_800_000_000_000;

function policyAtVersion(
  version: number,
  primaryVendorId: 'speechmatics' | 'assemblyai' | 'soniox'
): VendorRoutingPolicy {
  const policy = defaultRoutingPolicy(NOW + version);
  return {
    ...policy,
    version,
    routes: policy.routes.map((route) =>
      route.capability === 'stt.batch'
        ? {
            ...route,
            primaryVendorId,
            fallbackVendorIds:
              primaryVendorId === 'speechmatics' ? ['assemblyai'] : ['speechmatics'],
          }
        : route
    ),
  };
}

function audit(label: string) {
  return {
    actorUserId: null,
    action: 'routing_policy.update' as const,
    target: label,
    detail: { label },
  };
}

describe('InMemoryStore routing-policy CAS', () => {
  it('initializes only once and isolates stored state from caller mutation', async () => {
    const store = new InMemoryStore();
    const initial = policyAtVersion(0, 'speechmatics');

    await expect(store.initializeRoutingPolicy(initial)).resolves.toBe(true);
    await expect(store.initializeRoutingPolicy(policyAtVersion(7, 'assemblyai'))).resolves.toBe(
      false
    );

    initial.routes[0]?.fallbackVendorIds.push('soniox');
    const firstRead = await store.getRoutingPolicySnapshot();
    expect(firstRead).toMatchObject({ revision: 0 });
    expect(firstRead.policy).toEqual(policyAtVersion(0, 'speechmatics'));

    const exposed = firstRead.policy as VendorRoutingPolicy;
    exposed.routes[0]?.fallbackVendorIds.push('soniox');
    await expect(store.getRoutingPolicySnapshot()).resolves.toEqual({
      revision: 0,
      policy: policyAtVersion(0, 'speechmatics'),
    });
  });

  it('allows exactly one concurrent writer and records exactly one matching audit', async () => {
    const store = new InMemoryStore();
    await store.initializeRoutingPolicy(policyAtVersion(0, 'speechmatics'));

    const [first, second] = await Promise.all([
      store.applyRoutingPolicy({
        expectedRevision: 0,
        policy: policyAtVersion(1, 'assemblyai'),
        audit: audit('assemblyai-won'),
      }),
      store.applyRoutingPolicy({
        expectedRevision: 0,
        policy: policyAtVersion(1, 'soniox'),
        audit: audit('soniox-won'),
      }),
    ]);

    expect([first.status, second.status].sort()).toEqual(['applied', 'conflict']);
    const winner = first.status === 'applied' ? 'assemblyai-won' : 'soniox-won';
    const snapshot = await store.getRoutingPolicySnapshot();
    const stored = snapshot.policy as VendorRoutingPolicy;
    expect(snapshot.revision).toBe(1);
    expect(stored.version).toBe(1);
    expect(stored.routes.find((route) => route.capability === 'stt.batch')?.primaryVendorId).toBe(
      winner === 'assemblyai-won' ? 'assemblyai' : 'soniox'
    );

    const entries = await store.listAuditLog(10);
    expect(entries).toHaveLength(1);
    expect(entries[0]).toMatchObject({ action: 'routing_policy.update', target: winner });
  });

  it('leaves policy and audit byte-equivalent when a stale writer conflicts', async () => {
    const store = new InMemoryStore();
    await store.initializeRoutingPolicy(policyAtVersion(0, 'speechmatics'));
    await store.applyRoutingPolicy({
      expectedRevision: 0,
      policy: policyAtVersion(1, 'assemblyai'),
      audit: audit('v1'),
    });
    const before = await store.getRoutingPolicySnapshot();
    const beforeAudit = await store.listAuditLog(10);

    await expect(
      store.applyRoutingPolicy({
        expectedRevision: 0,
        policy: policyAtVersion(1, 'soniox'),
        audit: audit('stale'),
      })
    ).resolves.toEqual({ status: 'conflict', currentRevision: 1 });

    expect(JSON.stringify(await store.getRoutingPolicySnapshot())).toBe(JSON.stringify(before));
    await expect(store.listAuditLog(10)).resolves.toEqual(beforeAudit);
  });

  it('rejects a policy whose embedded version does not advance exactly once', async () => {
    const store = new InMemoryStore();
    await store.initializeRoutingPolicy(policyAtVersion(3, 'speechmatics'));

    await expect(
      store.applyRoutingPolicy({
        expectedRevision: 3,
        policy: policyAtVersion(5, 'assemblyai'),
        audit: audit('jumped'),
      })
    ).rejects.toThrow('routing policy version must advance exactly once');
    await expect(store.getRoutingPolicySnapshot()).resolves.toEqual({
      revision: 3,
      policy: policyAtVersion(3, 'speechmatics'),
    });
    await expect(store.listAuditLog(10)).resolves.toEqual([]);
  });

  it('clones audit detail at the atomic apply boundary', async () => {
    const store = new InMemoryStore();
    await store.initializeRoutingPolicy(policyAtVersion(0, 'speechmatics'));
    const detail = { changes: [{ kind: 'primary', after: 'assemblyai' }] };

    await store.applyRoutingPolicy({
      expectedRevision: 0,
      policy: policyAtVersion(1, 'assemblyai'),
      audit: {
        actorUserId: null,
        action: 'routing_policy.repair',
        target: 'v1',
        detail,
      },
    });
    detail.changes[0] = { kind: 'primary', after: 'soniox' };

    expect((await store.listAuditLog(1))[0]?.detail).toEqual({
      changes: [{ kind: 'primary', after: 'assemblyai' }],
    });
  });

  it('leaves policy, revision, and audit unchanged when an input cannot be cloned', async () => {
    const store = new InMemoryStore();
    await store.initializeRoutingPolicy(policyAtVersion(0, 'speechmatics'));
    const before = await store.getRoutingPolicySnapshot();

    await expect(
      store.applyRoutingPolicy({
        expectedRevision: 0,
        policy: policyAtVersion(1, 'assemblyai'),
        audit: {
          actorUserId: null,
          action: 'routing_policy.update',
          target: 'v1',
          detail: { uncloneable: () => 'never persisted' },
        },
      })
    ).rejects.toThrow();

    await expect(store.getRoutingPolicySnapshot()).resolves.toEqual(before);
    await expect(store.listAuditLog(10)).resolves.toEqual([]);
  });
});
