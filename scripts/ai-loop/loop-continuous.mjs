#!/usr/bin/env node
// Continuous loop driver: runs `run.mjs` turn after turn until a safe stop
// condition (a gate, blocker, budget stop, failure, or empty queue), so the loop
// "keeps working on its own" within one invocation. Each turn is a fresh
// `run.mjs` process (isolated); this wrapper only decides whether to run another.
//
//   node scripts/ai-loop/loop-continuous.mjs --live [--max-turns N] [run.mjs flags...]
//
// Defaults to --dry-run (one planning pass, then stop) unless --live is passed.
// The per-turn safety gates in run.mjs still apply to every turn.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { decideContinue } from './lib/continue.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const RUN = join(HERE, 'run.mjs');
const RUN_LOG = join(HERE, '..', '..', 'docs', 'project', 'redesign', 'loop-runs', 'runs.jsonl');

function lastRunEvent() {
  try {
    const lines = readFileSync(RUN_LOG, 'utf8').trim().split('\n');
    for (let i = lines.length - 1; i >= 0; i -= 1) {
      const rec = JSON.parse(lines[i]);
      if (rec.event) return rec.event;
    }
  } catch {
    /* no log yet */
  }
  return null;
}

function parseMaxTurns(argv) {
  const i = argv.indexOf('--max-turns');
  const n = i >= 0 ? Number(argv[i + 1]) : Number.NaN;
  return Number.isFinite(n) && n > 0 ? n : 10; // default cap
}

function passthroughArgs(argv) {
  // Drop our own --max-turns pair; forward the rest to run.mjs.
  const out = [];
  for (let i = 2; i < argv.length; i += 1) {
    if (argv[i] === '--max-turns') {
      i += 1;
      continue;
    }
    out.push(argv[i]);
  }
  return out;
}

function main() {
  const maxTurns = parseMaxTurns(process.argv);
  const forward = passthroughArgs(process.argv);
  const live = forward.includes('--live');
  console.log(
    `# Lumen AI Loop — continuous (${live ? 'LIVE' : 'dry-run'}, max ${maxTurns} turns)\n`
  );

  for (let turn = 1; turn <= maxTurns; turn += 1) {
    console.log(`----- turn ${turn}/${maxTurns} -----`);
    try {
      const out = execFileSync('node', [RUN, ...forward], { encoding: 'utf8' });
      process.stdout.write(out);
    } catch (e) {
      // run.mjs itself failed to launch; stop.
      console.error(`Turn ${turn} runner error: ${e.message}`);
      break;
    }

    // Dry-run does not advance the queue (it always "would execute" or gates);
    // one pass is enough to preview.
    if (!live) {
      console.log('\n(dry-run: single pass — pass --live to actually drain the queue)');
      break;
    }

    const ev = lastRunEvent();
    const decision = decideContinue(ev);
    if (!decision.continue) {
      console.log(`\nStopping after turn ${turn}: ${decision.reason} (last event: ${ev}).`);
      break;
    }
    console.log(`\nContinuing: ${decision.reason}.\n`);
  }
}

main();
