// Skill selection for the loop: decide which gstack workflow the turn should run
// based on the ticket's type and lifecycle stage. Pure + unit-tested. The runner
// puts the chosen skill into the executor prompt so the turn runs it.
//
// Lifecycle → skill:
//   bug ticket, not yet understood        → investigate
//   feature/large, no design doc yet      → spec (shape it into an executable plan)
//   Ready + planned                       → implement (do the ticket)
//   In Review                             → review (pre-landing check)
//   Done/verified locally, unshipped      → ship
// Type is read from a `**Type:**` field if present, else inferred from the title.

/** Explicit type field or inferred from the title. */
export function ticketType(ticket) {
  const explicit = ticket?.type?.toString().toLowerCase();
  if (explicit && ['bug', 'feature', 'chore', 'docs', 'test', 'research'].includes(explicit)) {
    return explicit;
  }
  const t = `${ticket?.title ?? ''}`.toLowerCase();
  // Note: "regression" alone is NOT a bug hint — "regression fixtures/tests" are test
  // infra. A real bug says fix/broken/crash/error/fails.
  if (/\b(bug|fix|broken|crash|fails?|error|incorrect)\b/.test(t)) return 'bug';
  if (/\b(document|docs|readme|runbook)\b/.test(t)) return 'docs';
  if (/\b(fixture|harness|test|coverage|regression fixtures)\b/.test(t)) return 'test';
  if (/\b(research|synthesis|benchmark|analysis|competitive)\b/.test(t)) return 'research';
  if (/\b(chore|cleanup|refactor|bump|rename|lint)\b/.test(t)) return 'chore';
  return 'feature';
}

/**
 * Choose the gstack skill for this turn.
 * @param {object} ticket parsed ticket (id, title, status, track, type?)
 * @param {object} ctx
 * @param {boolean} ctx.hasDesignDoc a design doc exists for this branch/feature
 * @param {'green'|'red'} ctx.risk
 * @returns {{skill:string, type:string, rationale:string}}
 */
export function selectSkill(ticket, { hasDesignDoc = false, risk = 'red' } = {}) {
  const type = ticketType(ticket);
  const status = (ticket?.status ?? '').toLowerCase();

  if (status === 'in review') {
    return { skill: 'review', type, rationale: 'ticket is In Review → pre-landing review' };
  }
  if (type === 'bug') {
    return { skill: 'investigate', type, rationale: 'bug ticket → root-cause investigation first' };
  }
  if (type === 'research') {
    return { skill: 'office-hours', type, rationale: 'research/exploration → shaping' };
  }
  // A large/high-risk feature with no design doc should be shaped before coding.
  if (type === 'feature' && risk === 'red' && !hasDesignDoc) {
    return {
      skill: 'spec',
      type,
      rationale: 'red feature without a design doc → author an executable spec first',
    };
  }
  // Everything else: just implement the ticket's scope.
  return { skill: 'implement', type, rationale: `${type} ticket, planned → implement` };
}
