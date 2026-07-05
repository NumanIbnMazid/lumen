#!/usr/bin/env node
// Speech benchmark runner (LUM-0032). Thin orchestrator over the unit-tested
// scorer in @lumen/ai-providers (benchmark-cli.ts, executed with the repo's
// tsx). Offline mode scores the manifest's precomputed `hypothesis` fields —
// no network, no credits. Live mode (fill hypotheses by calling the API's
// /transcribe/batch with real audio) is intentionally NOT implemented until
// real Bengali audio fixtures exist; it exits loudly instead of pretending.
//
// usage:
//   node scripts/benchmark/run.mjs --offline [manifest.json] [--out <dir>]
//   node scripts/benchmark/run.mjs --live    (not implemented yet)
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const DEFAULT_MANIFEST = join(repoRoot, 'docs/project/redesign/benchmarks/fixtures.sample.json');

const args = process.argv.slice(2);
if (args.includes('--live')) {
  console.error(
    '[benchmark] --live is not implemented yet: it needs real audio fixtures and burns vendor credits.\n' +
      '[benchmark] Add audio + wire /transcribe/batch calls in scripts/benchmark/run.mjs, or use --offline.'
  );
  process.exit(2);
}
if (!args.includes('--offline')) {
  console.error('usage: node scripts/benchmark/run.mjs --offline [manifest.json] [--out <dir>]');
  process.exit(2);
}

const positional = args.filter((a, i) => !a.startsWith('--') && args[i - 1] !== '--out');
const manifest = resolve(positional[0] ?? DEFAULT_MANIFEST);
if (!existsSync(manifest)) {
  console.error(`[benchmark] manifest not found: ${manifest}`);
  process.exit(2);
}
const outIdx = args.indexOf('--out');
const outArgs = outIdx >= 0 && args[outIdx + 1] ? ['--out', resolve(args[outIdx + 1])] : [];

// tsx lives in apps/api's devDependencies; run the scorer through that filter
// so no new toolchain is introduced for the benchmark.
const cli = join(repoRoot, 'packages/ai-providers/src/benchmark-cli.ts');
const result = spawnSync(
  'pnpm',
  ['--filter', '@lumen/api', 'exec', 'tsx', cli, manifest, ...outArgs],
  { cwd: repoRoot, stdio: 'inherit' }
);
process.exit(result.status ?? 1);
