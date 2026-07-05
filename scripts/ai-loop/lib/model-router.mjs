// Model selection for the loop: choose the cheapest model that fits the task,
// stepping up for hard reasoning and stepping DOWN when the token budget runs low.
// Pure + unit-tested. The runner passes the resolved model id to the executor.
//
// Tiers, cheapest → most capable:
//   haiku  — trivial mechanical edits (typo, fixture bump, tiny docs)
//   sonnet — normal implementation / QA / straightforward docs
//   opus   — complex or high-blast-radius code, investigation, review
//   fable  — hardest reasoning: architecture, planning, big features (Mythos tier)

export const MODEL_IDS = {
  haiku: 'claude-haiku-4-5-20251001',
  sonnet: 'claude-sonnet-5',
  opus: 'claude-opus-4-8',
  fable: 'claude-fable-5',
};

// Order matters: index = capability/cost tier.
export const TIER_ORDER = ['haiku', 'sonnet', 'opus', 'fable'];

/** Skills that need the deepest reasoning → top tier. */
const DEEP_REASONING_SKILLS = new Set([
  'office-hours',
  'plan-eng-review',
  'plan-ceo-review',
  'plan-design-review',
  'autoplan',
  'spec',
]);

/** Skills that are moderate reasoning → opus. */
const MODERATE_SKILLS = new Set(['investigate', 'review', 'cso', 'design-review']);

/** Trivial-work hints in a title → allow haiku. */
const TRIVIAL_HINTS = /\b(typo|rename|bump|formatting|lint|changelog|readme)\b/i;

/** Step a tier name down by n (toward cheaper), clamped. */
export function stepDown(tier, n = 1) {
  const i = Math.max(0, TIER_ORDER.indexOf(tier) - n);
  return TIER_ORDER[i];
}

/**
 * Choose a model tier for a turn.
 * @param {object} o
 * @param {'green'|'red'} o.risk
 * @param {string} o.skill selected gstack skill (or 'implement')
 * @param {string} [o.title] ticket title (for trivial-work detection)
 * @param {string} [o.priority] P0..P3
 * @param {number} [o.dailyRemainingFraction] 0..1 of daily token budget left
 * @returns {{tier:string, model:string, rationale:string}}
 */
export function selectModel({
  risk,
  skill,
  title = '',
  priority = 'P2',
  dailyRemainingFraction = 1,
} = {}) {
  let tier;
  let why;

  if (DEEP_REASONING_SKILLS.has(skill)) {
    // Planning/architecture: hardest reasoning. P0/P1 → fable, else opus.
    tier = priority === 'P0' || priority === 'P1' ? 'fable' : 'opus';
    why = `deep-reasoning skill (${skill})`;
  } else if (MODERATE_SKILLS.has(skill)) {
    tier = 'opus';
    why = `moderate-reasoning skill (${skill})`;
  } else if (risk === 'red') {
    // Implementing high-blast-radius code needs a strong model.
    tier = priority === 'P0' ? 'fable' : 'opus';
    why = 'red-risk implementation';
  } else if (TRIVIAL_HINTS.test(title)) {
    tier = 'haiku';
    why = 'trivial mechanical edit';
  } else {
    tier = 'sonnet';
    why = 'standard green implementation';
  }

  // Token-efficiency guard: if the daily budget is nearly spent, drop a tier
  // (never below haiku) so the loop keeps working cheaply instead of stopping.
  if (dailyRemainingFraction <= 0.15 && tier !== 'haiku') {
    const cheaper = stepDown(tier, 1);
    why += `; budget low (${Math.round(dailyRemainingFraction * 100)}% left) → stepped down to ${cheaper}`;
    tier = cheaper;
  }

  return { tier, model: MODEL_IDS[tier], rationale: why };
}

/** Env/flag override: --model <tier|id> or LUMEN_LOOP_MODEL. Returns a model id or null. */
export function modelOverride(env = {}, argv = []) {
  let v = null;
  for (let i = 0; i < argv.length; i += 1) if (argv[i] === '--model') v = argv[i + 1];
  v = v ?? env.LUMEN_LOOP_MODEL ?? null;
  if (!v) return null;
  const key = v.toString().toLowerCase();
  if (MODEL_IDS[key]) return MODEL_IDS[key]; // a tier name
  return v; // assume a raw model id
}
