#!/usr/bin/env node
// Lumen AI Loop runner (LUM-0040).
//
// SAFETY MODEL
//   Default mode is --dry-run: NEVER spawns an agent, sends a notification, or
//   mutates git. It selects a ticket, classifies its blast radius, decides the
//   turn action, builds a bounded bundle, estimates tokens, and writes a
//   checkpoint + run-log entry.
//
//   --live enables real execution, gated by:
//     - autonomy mode (full|hybrid|human, default full) + risk classifier;
//       red/unknown tickets in `full` need --allow-red-unattended (off by default);
//     - a live preflight (A2): needs an email fallback OR --allow-notify-spof,
//       and a clean worktree;
//     - post-execution guards: verification, diff-scope, secret scan — a bad
//       turn is NOT committed. The executor is Claude by default.
//
// See docs/project/redesign/ai-loop-engineering.md and the LUM-0040 design doc.
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { actionableSorted, loadTickets } from './lib/board.mjs';
import { classifyResult, estimateTokens, retryDelaySeconds } from './lib/budget.mjs';
import {
  LOOP_RUNS_DIR,
  appendRunLog,
  buildContextBundle,
  writeCheckpoint,
} from './lib/context.mjs';
import { resolveExecutor, runExecutor } from './lib/executor.mjs';
import {
  changedFilesSince,
  changedLinesSince,
  headSha,
  isTestFile,
  isWorktreeClean,
  showFileAtRef,
} from './lib/git.mjs';
import { assertionIntegrityOk, checkDiffScope, scanSecrets } from './lib/guard.mjs';
import { modelOverride, selectModel } from './lib/model-router.mjs';
import { notifyOwner } from './lib/notify.mjs';
import { decideTurn, pickRunnable, preflightLive } from './lib/orchestrate.mjs';
import { allowRedUnattended, parseVerificationCommands, resolveMode } from './lib/policy.mjs';
import { selectSkill } from './lib/skill-router.mjs';
import {
  DEFAULT_DAILY_CAP,
  DEFAULT_STARVATION_THRESHOLD,
  bumpGreenSinceRed,
  dailyTotal,
  gateNotifyDue,
  loadState,
  overDailyCap,
  recordGateNotify,
  recordTokens,
  resetGreenSinceRed,
  saveState,
  shouldNudgeRedStarvation,
} from './lib/state.mjs';

function parseArgs(argv) {
  const args = {
    dryRun: true,
    ticket: null,
    json: false,
    notifyTest: false,
    tokenLimit: 200000,
    live: false,
  };
  for (let i = 2; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === '--live') {
      args.live = true;
      args.dryRun = false;
    } else if (a === '--dry-run') args.dryRun = true;
    else if (a === '--json') args.json = true;
    else if (a === '--notify-test') args.notifyTest = true;
    else if (a === '--ticket') args.ticket = argv[++i];
    else if (a === '--token-limit') args.tokenLimit = Number(argv[++i]);
  }
  return args;
}

function currentBranch() {
  try {
    return execFileSync('git', ['rev-parse', '--abbrev-ref', 'HEAD'], { encoding: 'utf8' }).trim();
  } catch {
    return 'unknown';
  }
}

/**
 * Notify the owner. `severity` routes channels: 'common' → WhatsApp only (routine
 * FYI); 'urgent' → WhatsApp + email (needs your review/action).
 */
function alert(payload, live, severity = 'urgent') {
  return notifyOwner(payload, { live, severity });
}

function main() {
  const argv = process.argv;
  const args = parseArgs(argv);
  const branch = currentBranch();
  const mode = resolveMode(process.env, argv);
  const executor = resolveExecutor(process.env, argv);
  const allowRed = allowRedUnattended(process.env, argv);
  const tickets = loadTickets();
  // Selection: with --ticket, target exactly that ticket. Otherwise pick the next
  // ticket the loop can actually RUN (skipping tickets that would only gate), so a
  // red ticket at the top doesn't halt progress on green work below it. `skippedRed`
  // remembers reds that were passed over, for the starvation nudge.
  const sorted = actionableSorted(tickets, args.ticket ? { onlyId: args.ticket } : {});
  let skippedRed = [];
  let ticket;
  // `noGreen` = no unattended-runnable (green) ticket exists, so we're only
  // gating the top red as a fallback. Used to print an honest "nothing to
  // auto-run" summary instead of a message that reads like a per-ticket error.
  let noGreen = false;
  if (args.ticket) {
    ticket = sorted[0] ?? null;
  } else {
    const picked = pickRunnable(sorted, { mode, allowRed });
    skippedRed = picked.skippedRed;
    ticket = picked.ticket ?? sorted[0] ?? null; // fall back to top (will gate) or none
    noGreen = !picked.ticket && ticket != null;
  }

  if (args.notifyTest) {
    const preview = alert(
      {
        ticketId: ticket?.id ?? 'LUM-0040',
        branch,
        blocker: 'Notification channel test (dry-run)',
        tried: 'n/a',
        action: 'No action needed — dry-run test of the notifier.',
        resume: 'node scripts/ai-loop/run.mjs --dry-run',
      },
      false
    );
    console.log('[notify-test] would send:\n');
    console.log(preview.subject);
    console.log('---');
    console.log(preview.body);
    console.log('---');
    console.log('channels:', JSON.stringify(preview.results, null, 2));
    return;
  }

  const decision = decideTurn({ ticket, mode, allowRed, live: args.live });

  if (decision.action === 'none') {
    console.log('No actionable (Ready / In Progress) ticket found on the board.');
    appendRunLog({ event: 'select', outcome: 'none', branch, mode });
    return;
  }

  const bundle = buildContextBundle(ticket);
  const tokens = estimateTokens(bundle);
  const baseSummary = [
    `Selected ${ticket.id} — ${ticket.title}`,
    `Status ${ticket.status} · Track ${ticket.track} · Priority ${ticket.priority}`,
    `Mode ${mode} · Executor ${executor} · Risk ${decision.risk} · Action ${decision.action}`,
    `Context bundle ~${tokens} tokens (limit ${args.tokenLimit}).`,
  ].join('\n');

  // -------- DRY RUN: plan only, no side effects --------
  if (!args.live) {
    const checkpoint = writeCheckpoint(ticket, `${baseSummary}\n${decision.reason}`);
    appendRunLog({
      event: 'plan',
      mode,
      executor,
      risk: decision.risk,
      action: decision.action,
      branch,
      ticket: ticket.id,
      tokens,
      checkpoint: checkpoint.replace(`${process.cwd()}/`, ''),
    });
    if (args.json) {
      console.log(
        JSON.stringify({ ticket, mode, executor, decision, tokens, checkpoint }, null, 2)
      );
    } else {
      console.log('# Lumen AI Loop — dry run\n');
      console.log(baseSummary);
      console.log(`Decision: ${decision.reason}`);
      console.log(`\nCheckpoint written: ${checkpoint.replace(`${process.cwd()}/`, '')}`);
    }
    return;
  }

  // -------- LIVE: gated real execution --------

  // Gate: this ticket is not eligible to run unattended in the current mode.
  if (decision.action === 'gate') {
    // Dedup gate notifications so a SCHEDULED loop doesn't alert for the same
    // ticket every interval — notify at most once per ticket per window.
    const gateStateFile = join(LOOP_RUNS_DIR, 'loop-state.json');
    const gateState = loadState(gateStateFile);
    const nowMs = Date.parse(new Date().toISOString());
    const due = gateNotifyDue(gateState, ticket.id, nowMs);
    let notify = [];
    if (due) {
      const preview = alert(
        {
          ticketId: ticket.id,
          branch,
          blocker: `Approval needed — ${decision.reason}`,
          tried: 'classified as needing owner approval before an autonomous edit',
          action: `Review ${ticket.id} and run it yourself, or re-run the loop with the appropriate mode/flag.`,
          resume: `node scripts/ai-loop/run.mjs --ticket ${ticket.id} --live --allow-red-unattended`,
        },
        true
      );
      saveState(gateStateFile, recordGateNotify(gateState, ticket.id, nowMs));
      notify = preview.channels;
    }
    appendRunLog({
      event: 'gated',
      mode,
      risk: decision.risk,
      branch,
      ticket: ticket.id,
      notified: due,
      notify,
    });
    console.log(
      `GATED: ${ticket.id} — ${decision.reason}. ${due ? 'Owner notified.' : 'Already notified recently (suppressed).'}`
    );
    if (noGreen) {
      const reds = skippedRed.length ? skippedRed.join(', ') : ticket.id;
      console.log(
        `No green (unattended-runnable) tickets on the board — nothing to auto-run. ` +
          `${skippedRed.length || 1} red ticket(s) need oversight: ${reds}. ` +
          `This is expected for product/UI work: run them in an interactive session, or ` +
          `force one with --allow-red-unattended. Mark done work In Review/Done and asset-blocked ` +
          `work Blocked so the board reflects reality.`
      );
    }
    return;
  }

  // Preflight (A2 notify-SPOF + clean worktree).
  const pf = preflightLive({ env: process.env, argv, worktreeClean: isWorktreeClean() });
  if (!pf.ok) {
    console.error('LIVE preflight failed:');
    for (const b of pf.blockers) console.error(`  - ${b}`);
    appendRunLog({
      event: 'preflight_fail',
      mode,
      branch,
      ticket: ticket.id,
      blockers: pf.blockers,
    });
    return;
  }

  // Daily token-budget guard (persistent, crash-safe, dedupes retries).
  const stateFile = join(LOOP_RUNS_DIR, 'loop-state.json');
  const today = new Date().toISOString().slice(0, 10); // UTC date
  const dailyCap = Number(process.env.LUMEN_LOOP_DAILY_CAP ?? DEFAULT_DAILY_CAP);
  let loopState = loadState(stateFile);
  if (overDailyCap(loopState, today, dailyCap)) {
    console.error(
      `Daily token budget reached (${dailyTotal(loopState, today)}/${dailyCap} for ${today}). Stopping — resets at UTC midnight.`
    );
    appendRunLog({
      event: 'budget_stop',
      mode,
      branch,
      ticket: ticket.id,
      day: today,
      cap: dailyCap,
    });
    return;
  }

  // Decide the gstack skill for this ticket and the model (token-aware). A prior
  // /spec turn drops a `docs/project/redesign/<TICKET>-*-spec.md`; detecting it flips
  // the router from /spec to /implement so the loop advances a feature across turns
  // instead of re-speccing forever.
  const hasDesignDoc = specDocExists(ticket.id);
  const skillChoice = selectSkill(ticket, { risk: decision.risk, hasDesignDoc });
  const dailyRemainingFraction = Math.max(0, (dailyCap - dailyTotal(loopState, today)) / dailyCap);
  const modelChoice = selectModel({
    risk: decision.risk,
    skill: skillChoice.skill,
    title: ticket.title ?? '',
    priority: ticket.priority ?? 'P2',
    dailyRemainingFraction,
  });
  const model = modelOverride(process.env, argv) ?? modelChoice.model;
  // Tell the executor which skill to run, prepended to the context bundle.
  const skillLine =
    skillChoice.skill === 'implement'
      ? '## This turn\nImplement this ticket directly (no skill needed).'
      : `## This turn\nRun the gstack skill \`/${skillChoice.skill}\` for this ticket (${skillChoice.rationale}).`;
  const turnBundle = `${skillLine}\n\n${bundle}`;
  console.log(
    `Skill: /${skillChoice.skill} (${skillChoice.type}) · Model: ${modelChoice.tier} (${modelChoice.rationale})`
  );

  // Execute one turn in the current worktree. (Dedicated-worktree isolation is
  // the next hardening step; today the clean-worktree preflight is the guard.)
  const base = headSha();
  const result = runExecutor({
    bundle: turnBundle,
    cwd: process.cwd(),
    live: true,
    executor,
    model,
    env: process.env,
  });

  // Classify provider/agent outcome first (credit/rate/auth/network).
  const cls = classifyResult({
    exitCode: result.exitCode,
    stdout: result.stdout,
    stderr: result.stderr,
  });
  if (cls.outcome !== 'ok') {
    const delay = retryDelaySeconds(cls.resetHint);
    // Notify-first: credit/rate/auth limits alert the owner (no silent sleep).
    const preview = alert(
      {
        ticketId: ticket.id,
        branch,
        blocker: `Executor blocked: ${cls.reason}${delay ? ` (reset in ~${delay}s)` : ''}`,
        tried: `ran ${executor} for ${ticket.id}`,
        action:
          cls.reason === 'auth_or_credentials'
            ? 'Re-authenticate the executor.'
            : 'Wait for the provider reset or top up credits.',
        resume: `node scripts/ai-loop/run.mjs --ticket ${ticket.id} --live`,
      },
      true
    );
    appendRunLog({
      event: 'blocked',
      reason: cls.reason,
      mode,
      branch,
      ticket: ticket.id,
      base,
      resetHint: cls.resetHint,
      notify: preview.results.map((r) => r.channel),
    });
    console.error(`BLOCKED: ${cls.reason}. Owner notified. Loop stopped (notify-first).`);
    return;
  }

  // Guards on the resulting diff.
  const changed = changedFilesSince(base).filter(Boolean);
  const changedLines = changedLinesSince(base);
  const verifyCmds = parseVerificationCommands(readTicketBody(ticket));
  const declaredGlobs = deriveGlobs(ticket);

  const scope = checkDiffScope(changed, declaredGlobs, { changedLines });
  const secrets = scanSecrets(changed.join('\n'));

  // Assertion-integrity: block a turn that weakens/deletes existing test assertions
  // (the "weaken the test to make it pass" failure mode). Compare before (base) vs
  // after (working tree) across the changed test files.
  const changedTests = changed.filter(isTestFile);
  let before = '';
  let after = '';
  for (const f of changedTests) {
    before += `${showFileAtRef(base, f)}\n`;
    try {
      after += `${readFileSync(f, 'utf8')}\n`;
    } catch {
      /* file deleted this turn → counts as assertions removed (correctly flagged) */
    }
  }
  const assertions = assertionIntegrityOk(before, after);

  const failures = [];
  if (!scope.ok) failures.push(`diff-scope: ${scope.reason} [${scope.offending.join(', ')}]`);
  if (!secrets.clean) failures.push(`secret-scan: ${secrets.hits.join(', ')}`);
  if (!assertions.ok) failures.push(`assertion-integrity: ${assertions.reason}`);
  if (verifyCmds.length === 0) {
    failures.push('no runnable verification commands in ticket (treated as unsafe)');
  }

  // Run verification commands. On a /spec turn the deliverable is RED-first tests
  // (they SHOULD fail), so a failing test command is expected — only typecheck-style
  // commands must pass. On any other turn, every command must pass.
  const isSpecTurn = skillChoice.skill === 'spec';
  for (const cmd of verifyCmds) {
    const isTestCmd = /\b(test|vitest|jest)\b/.test(cmd);
    try {
      execFileSync('bash', ['-lc', cmd], { encoding: 'utf8', stdio: 'pipe' });
    } catch {
      if (isSpecTurn && isTestCmd) continue; // red tests are the point of a spec turn
      failures.push(`verification failed: \`${cmd}\``);
      break;
    }
  }

  if (failures.length > 0) {
    const preview = alert(
      {
        ticketId: ticket.id,
        branch,
        blocker: `Guard rejected the turn (${failures.length} issue(s))`,
        tried: failures.join(' | '),
        action: `Review the changes for ${ticket.id}; nothing was committed.`,
        resume: `git diff ${base}`,
      },
      true
    );
    appendRunLog({
      event: 'guard_reject',
      mode,
      branch,
      ticket: ticket.id,
      base,
      failures,
      notify: preview.results.map((r) => r.channel),
    });
    console.error(`GUARD REJECT: ${failures.join(' | ')}. Nothing committed. Owner notified.`);
    return;
  }

  // Passed all guards. Advance the ticket status as part of the committed turn.
  // A /spec turn is NOT done — keep it In Progress so the NEXT turn (now that a spec
  // doc exists) routes to /implement. Any other completed turn moves it to In Review.
  const nextStatus = skillChoice.skill === 'spec' ? 'In Progress' : 'In Review';
  setTicketStatus(ticket, nextStatus);
  const ticketRel = ticket.path.replace(`${process.cwd()}/`, '');
  const toStage = [...new Set([...changed, ticketRel])];
  // Stage only these in-scope files, never `-A`; commit with a Conventional-Commits
  // message (a `WIP:` prefix is NOT a valid type and silently fails the commitlint hook).
  let commitErr = null;
  try {
    execFileSync('git', ['add', '--', ...toStage], { stdio: 'pipe' });
    execFileSync(
      'git',
      ['commit', '-m', `chore(ai-loop): autonomous turn for ${ticket.id} (${executor})`],
      { stdio: 'pipe' }
    );
  } catch (e) {
    commitErr = (e.stderr?.toString?.() || e.message || '').slice(0, 600);
  }
  const commit = headSha();
  // Verify the commit ACTUALLY landed (HEAD moved). A failed commit hook leaves
  // HEAD unchanged; do NOT report success or mark In Review in that case.
  if (commit === base) {
    const preview = alert(
      {
        ticketId: ticket.id,
        branch,
        blocker: 'Turn produced changes but the COMMIT FAILED — nothing was committed',
        tried: `${executor} ran and guards passed, but git commit was rejected: ${commitErr ?? 'HEAD did not advance'}`,
        action: `Review the changes in the working tree for ${ticket.id} and commit them by hand, or fix the commit hook.`,
        resume: `git status && git diff ${base}`,
      },
      true
    );
    appendRunLog({
      event: 'commit_failed',
      mode,
      executor,
      branch,
      ticket: ticket.id,
      base,
      error: commitErr,
      notify: preview.results.map((r) => r.channel),
    });
    console.error(
      `COMMIT FAILED: changes left in the working tree, ticket NOT moved. ${commitErr ?? ''}`
    );
    return;
  }
  // (ticket was already flipped to In Review before the commit, above)
  // Record this turn's token cost against the persistent daily budget (dedupe by commit).
  loopState = recordTokens(loopState, today, commit ?? base, tokens);
  // Starvation tracking: this green turn ran while some red tickets waited. Count the
  // green-since-red streak; when it crosses the threshold, add a nudge so a red
  // critical-path ticket doesn't wait forever, then reset the streak.
  let starvationNudge = '';
  if (skippedRed.length > 0) {
    loopState = bumpGreenSinceRed(loopState);
    if (shouldNudgeRedStarvation(loopState, DEFAULT_STARVATION_THRESHOLD)) {
      starvationNudge = ` ⚠️ ${skippedRed.length} red ticket(s) waiting for approval (${skippedRed.join(', ')}) — please review; they've been skipped for several green cycles.`;
      loopState = resetGreenSinceRed(loopState);
    }
  } else {
    loopState = resetGreenSinceRed(loopState);
  }
  saveState(stateFile, loopState);
  // Routine completion: WhatsApp only (common). If a red ticket is starving, the
  // nudge escalates it to urgent (both channels) so it isn't missed.
  const completeSeverity = starvationNudge ? 'urgent' : 'common';
  const preview = alert(
    {
      ticketId: ticket.id,
      branch,
      blocker: `Turn complete — ${ticket.id} moved to In Review`,
      tried: `${executor}/${modelChoice.tier} ran /${skillChoice.skill}; verification + guards passed; committed ${commit}`,
      action: `Review the diff and approve/merge when ready.${starvationNudge}`,
      resume: `git show ${commit}`,
    },
    true,
    completeSeverity
  );
  appendRunLog({
    event: 'turn_complete',
    mode,
    executor,
    model: modelChoice.tier,
    skill: skillChoice.skill,
    type: skillChoice.type,
    branch,
    ticket: ticket.id,
    base,
    commit,
    changedFiles: changed.length,
    spotCheck: scope.spotCheck,
    severity: completeSeverity,
    notify: preview.channels,
  });
  console.log(`DONE: ${ticket.id} committed ${commit}, moved to In Review. Owner notified.`);
}

/** Read a ticket's markdown body from disk. */
function readTicketBody(ticket) {
  try {
    return readFileSync(ticket.path, 'utf8');
  } catch {
    return '';
  }
}

/** True when a prior /spec turn dropped a spec doc for this ticket. */
function specDocExists(ticketId) {
  try {
    const dir = join(process.cwd(), 'docs', 'project', 'redesign');
    const re = new RegExp(`^${ticketId}\\b.*spec.*\\.md$`, 'i');
    return readdirSync(dir).some((f) => re.test(f));
  } catch {
    return false;
  }
}

/** Derive the allowed edit globs for a ticket. Conservative by track. */
function deriveGlobs(ticket) {
  const t = (ticket.track ?? '').toLowerCase();
  if (t.includes('operations')) return ['docs/**', 'scripts/**', '.github/**'];
  if (t.includes('desktop')) return ['apps/desktop/**', 'docs/**'];
  if (t.includes('cloud')) return ['apps/api/**', 'packages/**', 'docs/**'];
  if (t.includes('dashboard')) return ['apps/dashboard/**', 'apps/landing/**', 'docs/**'];
  return ['docs/**']; // fail-narrow
}

/** Set a ticket's Status (never Done — a human decides that). */
function setTicketStatus(ticket, status) {
  try {
    const body = readTicketBody(ticket);
    const next = body.replace(/(\*\*Status:\*\*\s*).+/, `$1${status}`);
    if (next !== body) writeFileSync(ticket.path, next);
  } catch {
    /* best effort; run-log commit SHA remains source of truth */
  }
}

main();
