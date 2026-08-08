import {
  defaultRoutingPolicy,
  defaultVendorSeed,
  validateRoutingPolicy,
} from '@lumen/ai-providers';
import type { VendorRoutingPolicy } from '@lumen/shared-contracts';
import { VendorRoutingPolicy as VendorRoutingPolicySchema } from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';

const MAX_PROBLEMS = 12;
const MAX_PROBLEM_LENGTH = 240;

const OPERATIONAL_VENDORS: Partial<Record<string, ReadonlySet<string>>> = {
  'stt.live': new Set(['speechmatics', 'soniox', 'elevenlabs', 'local', 'moonshine']),
  'stt.batch': new Set(['speechmatics', 'local', 'moonshine']),
  'llm.recap': new Set(['assemblyai']),
  'llm.chat': new Set(['assemblyai']),
};

const OPERATIONAL_SELECTOR_KINDS: Partial<Record<string, ReadonlySet<string>>> = {
  'stt.live': new Set(['language', 'planSlug', 'region']),
  'stt.batch': new Set(['language', 'planSlug', 'region']),
  'llm.recap': new Set(['planSlug', 'region']),
  'llm.chat': new Set(['planSlug', 'region']),
};

/**
 * Registry capability claims describe a vendor product; this list describes
 * adapters actually deployed in this API. Do not let an operator save a
 * first-choice route that can only fail closed at runtime.
 */
export function validateOperationalRoutingPolicy(policy: VendorRoutingPolicy): string[] {
  const problems: string[] = [];
  for (const route of policy.routes) {
    if (!route.enabled) continue;
    const supported = OPERATIONAL_VENDORS[route.capability];
    if (!supported) continue;
    const supportedSelectorKinds = OPERATIONAL_SELECTOR_KINDS[route.capability];
    for (const selector of route.selectors) {
      if (!supportedSelectorKinds?.has(selector.kind)) {
        problems.push(
          `${route.capability} ${selector.kind} selector '${selector.match}': this execution path cannot evaluate that selector kind`
        );
      }
    }
    const choices = [
      { vendorId: route.primaryVendorId, where: `${route.capability} primary` },
      ...route.fallbackVendorIds.map((vendorId, index) => ({
        vendorId,
        where: `${route.capability} fallback ${index + 1}`,
      })),
      ...route.selectors.map((selector) => ({
        vendorId: selector.vendorId,
        where: `${route.capability} ${selector.kind} selector '${selector.match}'`,
      })),
      ...(route.canary
        ? [{ vendorId: route.canary.vendorId, where: `${route.capability} canary` }]
        : []),
    ];
    for (const choice of choices) {
      if (!supported.has(choice.vendorId)) {
        problems.push(
          `${choice.where}: vendor '${choice.vendorId}' has no deployed ${route.capability} adapter`
        );
      }
    }
  }
  return problems;
}

export type RoutingPolicyState =
  | {
      state: 'valid';
      revision: number;
      policy: VendorRoutingPolicy;
      source: 'stored' | 'configured' | 'default';
    }
  | {
      state: 'invalid';
      revision: number;
      policy: null;
      problems: string[];
      suggestedReplacement: VendorRoutingPolicy;
    };

function safeProblems(problems: readonly string[]): string[] {
  return problems
    .slice(0, MAX_PROBLEMS)
    .map((problem) => problem.replaceAll(/[\r\n\t]+/g, ' ').slice(0, MAX_PROBLEM_LENGTH));
}

function validate(
  raw: unknown,
  revision: number,
  at: number,
  requireStoredRevision: boolean
): { policy: VendorRoutingPolicy | null; problems: string[] } {
  const parsed = VendorRoutingPolicySchema.safeParse(raw);
  if (!parsed.success) {
    return {
      policy: null,
      problems: ['Stored routing policy does not match the required schema.'],
    };
  }
  const problems = [
    ...validateRoutingPolicy(parsed.data, defaultVendorSeed(at)),
    ...validateOperationalRoutingPolicy(parsed.data),
  ];
  if (requireStoredRevision && parsed.data.version !== revision) {
    problems.unshift('Stored routing policy version does not match its authoritative revision.');
  }
  return {
    policy: problems.length === 0 ? parsed.data : null,
    problems: safeProblems(problems),
  };
}

/**
 * Read and validate the authoritative routing policy once. A stored value is
 * authoritative even when malformed: callers must fail closed and expose only
 * the safe repair representation, never silently activate a fallback.
 */
export async function readRoutingPolicyState(
  store: Pick<ControlPlaneStore, 'getRoutingPolicySnapshot'>,
  configuredPolicy: VendorRoutingPolicy | undefined,
  at: number
): Promise<RoutingPolicyState> {
  const snapshot = await store.getRoutingPolicySnapshot();
  if (snapshot.policy !== null) {
    const stored = validate(snapshot.policy, snapshot.revision, at, true);
    if (stored.policy) {
      return {
        state: 'valid',
        revision: snapshot.revision,
        policy: stored.policy,
        source: 'stored',
      };
    }
    return {
      state: 'invalid',
      revision: snapshot.revision,
      policy: null,
      problems: stored.problems,
      suggestedReplacement: {
        ...defaultRoutingPolicy(at),
        version: snapshot.revision,
      },
    };
  }

  const candidate = {
    ...(configuredPolicy ?? defaultRoutingPolicy(at)),
    version: snapshot.revision,
  };
  const fallback = validate(candidate, snapshot.revision, at, false);
  if (fallback.policy) {
    return {
      state: 'valid',
      revision: snapshot.revision,
      policy: fallback.policy,
      source: configuredPolicy ? 'configured' : 'default',
    };
  }
  return {
    state: 'invalid',
    revision: snapshot.revision,
    policy: null,
    problems: fallback.problems,
    suggestedReplacement: {
      ...defaultRoutingPolicy(at),
      version: snapshot.revision,
    },
  };
}

export function routingPolicyAdminResponse(state: RoutingPolicyState) {
  return state.state === 'valid'
    ? {
        state: 'valid' as const,
        revision: state.revision,
        policy: state.policy,
        problems: [] as string[],
        suggestedReplacement: null,
      }
    : {
        state: 'invalid' as const,
        revision: state.revision,
        policy: null,
        problems: state.problems,
        suggestedReplacement: state.suggestedReplacement,
      };
}
