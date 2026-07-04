#!/usr/bin/env node
// Lumen AI Loop runner (LUM-0040).
//
// SAFETY FIRST: default mode is --dry-run. In dry-run the runner NEVER executes
// an agent, NEVER sends a notification, and NEVER mutates git. It only:
//   - selects the next ticket from the repo-local board,
//   - builds a bounded context bundle,
//   - estimates the token budget,
//   - writes a checkpoint + run-log entry.
//
// Live execution (--live) is intentionally gated and, for now, refuses to run
// unattended agent turns until a human enables it per-ticket. This mirrors the
// AI Loop Engineering safety rails in docs/project/redesign/ai-loop-engineering.md.
import { execSync } from 'node:child_process';
import { loadTickets, selectNextTicket } from './lib/board.mjs';
import { estimateTokens } from './lib/budget.mjs';
import { appendRunLog, buildContextBundle, writeCheckpoint } from './lib/context.mjs';
import { notifyOwner } from './lib/notify.mjs';

function parseArgs(argv) {
  const args = { dryRun: true, ticket: null, json: false, notifyTest: false, tokenLimit: 200000 };
  for (let i = 2; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === '--live') args.dryRun = false;
    else if (a === '--dry-run') args.dryRun = true;
    else if (a === '--json') args.json = true;
    else if (a === '--notify-test') args.notifyTest = true;
    else if (a === '--ticket') args.ticket = argv[++i];
    else if (a === '--token-limit') args.tokenLimit = Number(argv[++i]);
  }
  return args;
}

function currentBranch() {
  try {
    return execSync('git rev-parse --abbrev-ref HEAD', { encoding: 'utf8' }).trim();
  } catch {
    return 'unknown';
  }
}

function main() {
  const args = parseArgs(process.argv);
  const branch = currentBranch();
  const tickets = loadTickets();
  const ticket = selectNextTicket(tickets, args.ticket ? { onlyId: args.ticket } : {});

  if (args.notifyTest) {
    const preview = notifyOwner(
      {
        ticketId: ticket?.id ?? 'LUM-0040',
        branch,
        blocker: 'Notification channel test (dry-run)',
        tried: 'n/a',
        action: 'No action needed — this is a dry-run test of the notifier.',
        resume: 'node scripts/ai-loop/run.mjs --dry-run',
      },
      { live: false }
    );
    console.log('[notify-test] would send:\n');
    console.log(preview.subject);
    console.log('---');
    console.log(preview.body);
    console.log('---');
    console.log('channels:', JSON.stringify(preview.results, null, 2));
    return;
  }

  if (!ticket) {
    console.log('No actionable (Ready / In Progress) ticket found on the board.');
    appendRunLog({ event: 'select', outcome: 'none', branch });
    return;
  }

  const bundle = buildContextBundle(ticket);
  const tokens = estimateTokens(bundle);

  const summary = [
    `Selected ${ticket.id} — ${ticket.title}`,
    `Status ${ticket.status} · Track ${ticket.track} · Priority ${ticket.priority}`,
    `Context bundle ~${tokens} tokens (limit ${args.tokenLimit}).`,
    args.dryRun
      ? 'DRY-RUN: no agent executed, no notification sent, no git mutation.'
      : 'LIVE mode is gated: unattended agent execution is not enabled yet.',
  ].join('\n');

  const checkpoint = writeCheckpoint(ticket, summary);
  appendRunLog({
    event: 'loop',
    mode: args.dryRun ? 'dry-run' : 'live',
    branch,
    ticket: ticket.id,
    status: ticket.status,
    tokens,
    tokenLimit: args.tokenLimit,
    checkpoint: checkpoint.replace(`${process.cwd()}/`, ''),
  });

  if (!args.dryRun) {
    // Guard rail: refuse unattended agent execution until explicitly implemented
    // and approved. This keeps --live safe by default.
    console.error(
      'LIVE execution is not enabled in this build. The runner prepared a context ' +
        'bundle and checkpoint but will not spawn an agent unattended. See ' +
        'docs/project/redesign/ai-loop-engineering.md for the enablement steps.'
    );
  }

  if (args.json) {
    console.log(
      JSON.stringify({ ticket, tokens, tokenLimit: args.tokenLimit, checkpoint, branch }, null, 2)
    );
  } else {
    console.log('# Lumen AI Loop — dry run\n');
    console.log(summary);
    console.log(`\nCheckpoint written: ${checkpoint.replace(`${process.cwd()}/`, '')}`);
    console.log('\n----- CONTEXT BUNDLE PREVIEW (first 40 lines) -----');
    console.log(bundle.split('\n').slice(0, 40).join('\n'));
    console.log('----- END PREVIEW -----');
  }
}

main();
