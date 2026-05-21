#!/usr/bin/env node
/**
 * generate-audit-report.mjs
 *
 * Reads JSON artefacts produced by audit.sh and writes a single, self-contained
 * HTML audit report.
 *
 * Artefacts consumed (all under reports/):
 *   coverage/coverage-summary.json   Vitest v8 JSON summary
 *   clippy.json                      cargo clippy --message-format=json lines
 *   audit-js.json                    pnpm audit --json
 *   audit-rs.json                    cargo audit --json
 *   vitest.log                       Raw Vitest output (for failed test names)
 *
 * CLI flags:
 *   --started-at  ISO8601 timestamp
 *   --branch      git branch name
 *   --sha         short git SHA
 *   --output      path for the generated HTML file
 */

import fs from 'node:fs';
import path from 'node:path';
import { parseArgs } from 'node:util';

const { values: argv } = parseArgs({
  options: {
    'started-at': { type: 'string', default: new Date().toISOString() },
    branch: { type: 'string', default: 'unknown' },
    sha: { type: 'string', default: 'unknown' },
    output: { type: 'string', default: 'reports/audit.html' },
  },
});

const ROOT = path.resolve(import.meta.dirname ?? process.cwd(), '..');
const REPORTS = path.join(ROOT, 'reports');
const OUTPUT = path.resolve(argv.output);

// ── Helpers ──────────────────────────────────────────────────────────────────

function readJson(rel, fallback = null) {
  const p = path.join(REPORTS, rel);
  try {
    return JSON.parse(fs.readFileSync(p, 'utf8'));
  } catch {
    return fallback;
  }
}

function readText(rel, fallback = '') {
  const p = path.join(REPORTS, rel);
  try {
    return fs.readFileSync(p, 'utf8');
  } catch {
    return fallback;
  }
}

function esc(str) {
  return String(str)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function badge(label, value, color) {
  return `<span class="badge badge-${color}">${esc(label)}: <strong>${esc(String(value))}</strong></span>`;
}

// ── Coverage ─────────────────────────────────────────────────────────────────

function parseCoverage() {
  const summary = readJson('coverage/coverage-summary.json', null);
  if (!summary) return null;

  const total = summary.total ?? {};
  return {
    lines: total.lines?.pct ?? 0,
    statements: total.statements?.pct ?? 0,
    functions: total.functions?.pct ?? 0,
    branches: total.branches?.pct ?? 0,
    uncovered: Object.entries(summary)
      .filter(([k]) => k !== 'total')
      .flatMap(([file, data]) => {
        const pct = data.lines?.pct ?? 100;
        if (pct < 60) return [{ file: file.replace(ROOT, ''), pct }];
        return [];
      })
      .sort((a, b) => a.pct - b.pct)
      .slice(0, 20),
  };
}

// ── Clippy ───────────────────────────────────────────────────────────────────

function parseClippy() {
  const raw = readText('clippy.json', '');
  const issues = [];
  for (const line of raw.split('\n')) {
    if (!line.trim().startsWith('{')) continue;
    try {
      const msg = JSON.parse(line);
      if (msg.reason !== 'compiler-message') continue;
      const m = msg.message ?? {};
      if (!['warning', 'error'].includes(m.level)) continue;
      const span = (m.spans ?? [])[0] ?? {};
      issues.push({
        level: m.level,
        code: m.code?.code ?? null,
        message: m.message ?? '',
        file: span.file_name ?? '',
        line: span.line_start ?? 0,
      });
    } catch {
      /* ignore malformed lines */
    }
  }
  return issues;
}

// ── JS audit ─────────────────────────────────────────────────────────────────

function parseJsAudit() {
  const data = readJson('audit-js.json', {});
  const vulns = [];

  // pnpm audit JSON has either "advisories" (npm-style) or "vulnerabilities"
  const advisories = data.advisories ?? {};
  for (const [id, adv] of Object.entries(advisories)) {
    vulns.push({
      id,
      severity: adv.severity ?? 'unknown',
      title: adv.title ?? adv.module_name ?? id,
      module: adv.module_name ?? '',
      url: adv.url ?? adv.references ?? '',
    });
  }

  // Newer pnpm format uses vulnerabilities key
  const v2 = data.vulnerabilities ?? {};
  for (const [name, vdata] of Object.entries(v2)) {
    if (vulns.find((v) => v.module === name)) continue;
    vulns.push({
      id: name,
      severity: vdata.severity ?? 'unknown',
      title: vdata.name ?? name,
      module: name,
      url: '',
    });
  }

  const meta = data.metadata?.vulnerabilities ?? {};
  return {
    vulns,
    counts: {
      critical: meta.critical ?? vulns.filter((v) => v.severity === 'critical').length,
      high: meta.high ?? vulns.filter((v) => v.severity === 'high').length,
      moderate: meta.moderate ?? vulns.filter((v) => v.severity === 'moderate').length,
      low: meta.low ?? vulns.filter((v) => v.severity === 'low').length,
    },
  };
}

// ── Rust audit ────────────────────────────────────────────────────────────────

function parseRsAudit() {
  const data = readJson('audit-rs.json', null);
  if (!data || data._skipped) return null;
  const list = data.vulnerabilities?.list ?? [];
  return list.map((v) => ({
    id: v.advisory?.id ?? '',
    severity: v.advisory?.cvss?.severity ?? 'unknown',
    title: v.advisory?.title ?? v.advisory?.id ?? '',
    package: v.package?.name ?? '',
    version: v.package?.version ?? '',
    url: v.advisory?.url ?? `https://rustsec.org/advisories/${v.advisory?.id ?? ''}`,
  }));
}

// ── Vitest log parsing ────────────────────────────────────────────────────────

function parseVitestLog() {
  const log = readText('vitest.log', '');
  const failed = [];
  for (const line of log.split('\n')) {
    if (/^\s*✗|×\s/.test(line) || /FAIL\b/.test(line)) {
      failed.push(line.trim());
    }
  }
  return { failed: failed.slice(0, 50) };
}

// ── HTML generation ──────────────────────────────────────────────────────────

const NOW = argv['started-at'];
const BRANCH = argv.branch;
const SHA = argv.sha;

const coverage = parseCoverage();
const clippy = parseClippy();
const jsAudit = parseJsAudit();
const rsAudit = parseRsAudit();
const vitest = parseVitestLog();

const totalVulns =
  jsAudit.counts.critical +
  jsAudit.counts.high +
  jsAudit.counts.moderate +
  jsAudit.counts.low +
  (rsAudit?.length ?? 0);

const overallStatus = (() => {
  if (jsAudit.counts.critical > 0 || (rsAudit ?? []).some((v) => v.severity === 'critical'))
    return 'CRITICAL';
  if (jsAudit.counts.high > 0 || vitest.failed.length > 0) return 'NEEDS_ATTENTION';
  return 'HEALTHY';
})();

const statusColor = { CRITICAL: '#ef4444', NEEDS_ATTENTION: '#f59e0b', HEALTHY: '#22c55e' }[
  overallStatus
];

function severityColor(s) {
  return (
    {
      critical: '#ef4444',
      high: '#f97316',
      moderate: '#f59e0b',
      low: '#3b82f6',
      unknown: '#6b7280',
    }[s] || '#6b7280'
  );
}

function coverageColor(pct) {
  if (pct >= 80) return '#22c55e';
  if (pct >= 60) return '#f59e0b';
  return '#ef4444';
}

const coverageRows = coverage
  ? `
    <tr><td>Lines</td><td style="color:${coverageColor(coverage.lines)}">${coverage.lines.toFixed(1)}%</td></tr>
    <tr><td>Statements</td><td style="color:${coverageColor(coverage.statements)}">${coverage.statements.toFixed(1)}%</td></tr>
    <tr><td>Functions</td><td style="color:${coverageColor(coverage.functions)}">${coverage.functions.toFixed(1)}%</td></tr>
    <tr><td>Branches</td><td style="color:${coverageColor(coverage.branches)}">${coverage.branches.toFixed(1)}%</td></tr>
  `
  : '<tr><td colspan="2"><em>Coverage data not available</em></td></tr>';

const uncoveredRows = coverage?.uncovered.length
  ? coverage.uncovered
      .map(
        ({ file, pct }) =>
          `<tr><td class="mono">${esc(file)}</td><td style="color:${coverageColor(pct)}">${pct.toFixed(1)}%</td></tr>`
      )
      .join('\n')
  : '<tr><td colspan="2"><em>No low-coverage files detected</em></td></tr>';

const clippyRows = clippy.length
  ? clippy
      .map(
        ({ level, code, message, file, line }) => `
      <tr>
        <td><span class="badge" style="background:${level === 'error' ? '#ef4444' : '#f59e0b'}">${esc(level)}</span></td>
        <td class="mono">${code ? `<a href="#">${esc(code)}</a>` : ''}</td>
        <td>${esc(message)}</td>
        <td class="mono">${esc(file)}${line ? `:${line}` : ''}</td>
      </tr>`
      )
      .join('\n')
  : '<tr><td colspan="4"><em>No clippy diagnostics</em></td></tr>';

const jsVulnRows = jsAudit.vulns.length
  ? jsAudit.vulns
      .map(
        ({ severity, title, module: mod, url }) => `
      <tr>
        <td><span class="badge" style="background:${severityColor(severity)}">${esc(severity)}</span></td>
        <td class="mono">${esc(mod)}</td>
        <td>${url ? `<a href="${esc(url)}" target="_blank">${esc(title)}</a>` : esc(title)}</td>
      </tr>`
      )
      .join('\n')
  : '<tr><td colspan="3"><em>No JS vulnerabilities found</em></td></tr>';

const rsVulnRows =
  rsAudit === null
    ? '<tr><td colspan="4"><em>cargo-audit not installed (run install-test-tools.sh)</em></td></tr>'
    : rsAudit.length
      ? rsAudit
          .map(
            ({ id, severity, title, package: pkg, url }) => `
      <tr>
        <td><span class="badge" style="background:${severityColor(severity)}">${esc(severity)}</span></td>
        <td class="mono">${esc(pkg)}</td>
        <td>${esc(id)}</td>
        <td><a href="${esc(url)}" target="_blank">${esc(title)}</a></td>
      </tr>`
          )
          .join('\n')
      : '<tr><td colspan="4"><em>No Rust vulnerabilities found</em></td></tr>';

const failedTestRows = vitest.failed.length
  ? vitest.failed.map((t) => `<li class="mono">${esc(t)}</li>`).join('\n')
  : '<li><em>All unit tests passed</em></li>';

const html = `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Lumen Audit Report — ${esc(NOW.slice(0, 10))}</title>
<style>
  :root { --bg: #0f1117; --surface: #1a1d27; --border: #2a2d3e; --text: #e2e8f0; --muted: #94a3b8; }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { background: var(--bg); color: var(--text); font-family: system-ui, sans-serif; padding: 2rem; }
  h1 { font-size: 1.8rem; margin-bottom: .25rem; }
  h2 { font-size: 1.25rem; margin: 2rem 0 .75rem; border-bottom: 1px solid var(--border); padding-bottom: .5rem; }
  h3 { font-size: 1rem; margin: 1.25rem 0 .5rem; color: var(--muted); }
  .meta { font-size: .85rem; color: var(--muted); margin-bottom: 2rem; }
  .status { display: inline-block; padding: .3rem .8rem; border-radius: 999px; font-weight: 700; font-size: .9rem; background: ${statusColor}22; color: ${statusColor}; border: 1px solid ${statusColor}; margin-bottom: 1.5rem; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 1rem; margin-bottom: 1.5rem; }
  .card { background: var(--surface); border: 1px solid var(--border); border-radius: .5rem; padding: 1rem 1.25rem; }
  .card .num { font-size: 2rem; font-weight: 700; }
  .card .lbl { font-size: .8rem; color: var(--muted); margin-top: .2rem; }
  table { width: 100%; border-collapse: collapse; font-size: .875rem; margin-bottom: 1rem; }
  th { text-align: left; padding: .5rem .75rem; color: var(--muted); border-bottom: 1px solid var(--border); font-weight: 600; }
  td { padding: .45rem .75rem; border-bottom: 1px solid var(--border)22; vertical-align: top; }
  tr:last-child td { border-bottom: none; }
  .mono { font-family: monospace; font-size: .8rem; }
  .badge { display: inline-block; padding: .15rem .5rem; border-radius: .3rem; font-size: .75rem; font-weight: 600; background: #6b728033; color: #e2e8f0; }
  .badge-green { background: #22c55e22; color: #22c55e; }
  .badge-yellow { background: #f59e0b22; color: #f59e0b; }
  .badge-red { background: #ef444422; color: #ef4444; }
  a { color: #60a5fa; }
  ul { list-style: none; padding-left: 1rem; }
  ul li { margin: .25rem 0; }
  ul li::before { content: '▸ '; color: var(--muted); }
  section { margin-bottom: 2.5rem; }
  .scroll-x { overflow-x: auto; }
  footer { margin-top: 3rem; font-size: .8rem; color: var(--muted); text-align: center; }
</style>
</head>
<body>

<h1>🔍 Lumen Audit Report</h1>
<p class="meta">Branch: <strong>${esc(BRANCH)}</strong> · Commit: <code>${esc(SHA)}</code> · Generated: ${esc(NOW)}</p>
<div class="status">${overallStatus.replace('_', ' ')}</div>

<div class="grid">
  <div class="card">
    <div class="num" style="color:${coverageColor(coverage?.lines ?? 0)}">${coverage ? `${coverage.lines.toFixed(1)}%` : 'N/A'}</div>
    <div class="lbl">Line coverage</div>
  </div>
  <div class="card">
    <div class="num" style="color:${totalVulns > 0 ? '#ef4444' : '#22c55e'}">${totalVulns}</div>
    <div class="lbl">Security vulnerabilities</div>
  </div>
  <div class="card">
    <div class="num" style="color:${clippy.length > 0 ? '#f59e0b' : '#22c55e'}">${clippy.length}</div>
    <div class="lbl">Clippy diagnostics</div>
  </div>
  <div class="card">
    <div class="num" style="color:${vitest.failed.length > 0 ? '#ef4444' : '#22c55e'}">${vitest.failed.length}</div>
    <div class="lbl">Failed unit tests</div>
  </div>
</div>

<!-- ══ Test Coverage ══════════════════════════════════════════════════════════ -->
<section>
<h2>Test Coverage</h2>
<div class="scroll-x">
<table>
  <thead><tr><th>Metric</th><th>Coverage</th></tr></thead>
  <tbody>${coverageRows}</tbody>
</table>
</div>

<h3>Lowest-coverage files (lines &lt; 60%)</h3>
<div class="scroll-x">
<table>
  <thead><tr><th>File</th><th>Lines %</th></tr></thead>
  <tbody>${uncoveredRows}</tbody>
</table>
</div>
</section>

<!-- ══ Failed Tests ══════════════════════════════════════════════════════════ -->
<section>
<h2>Unit Test Results</h2>
<ul>${failedTestRows}</ul>
</section>

<!-- ══ Security: JS ══════════════════════════════════════════════════════════ -->
<section>
<h2>JavaScript Dependency Vulnerabilities</h2>
<p style="margin-bottom:.75rem;font-size:.875rem;color:var(--muted)">
  ${badge('Critical', jsAudit.counts.critical, 'red')}
  ${badge('High', jsAudit.counts.high, 'red')}
  ${badge('Moderate', jsAudit.counts.moderate, 'yellow')}
  ${badge('Low', jsAudit.counts.low, 'green')}
</p>
<div class="scroll-x">
<table>
  <thead><tr><th>Severity</th><th>Package</th><th>Advisory</th></tr></thead>
  <tbody>${jsVulnRows}</tbody>
</table>
</div>
</section>

<!-- ══ Security: Rust ════════════════════════════════════════════════════════ -->
<section>
<h2>Rust Dependency Vulnerabilities (RustSec)</h2>
<div class="scroll-x">
<table>
  <thead><tr><th>Severity</th><th>Crate</th><th>ID</th><th>Advisory</th></tr></thead>
  <tbody>${rsVulnRows}</tbody>
</table>
</div>
</section>

<!-- ══ Code Quality ══════════════════════════════════════════════════════════ -->
<section>
<h2>Rust Code Quality (Clippy)</h2>
<div class="scroll-x">
<table>
  <thead><tr><th>Level</th><th>Code</th><th>Message</th><th>Location</th></tr></thead>
  <tbody>${clippyRows}</tbody>
</table>
</div>
</section>

<!-- ══ Enhancement Opportunities ════════════════════════════════════════════ -->
<section>
<h2>Enhancement Opportunities</h2>
<ul>
  ${coverage && coverage.lines < 60 ? '<li>Coverage below 60% — add unit tests for core business logic paths</li>' : ''}
  ${coverage && coverage.functions < 50 ? '<li>Function coverage below 50% — many public functions have no test cases</li>' : ''}
  ${coverage && coverage.branches < 50 ? '<li>Branch coverage below 50% — add tests for conditional code paths and error cases</li>' : ''}
  ${clippy.filter((c) => c.level === 'warning').length > 0 ? `<li>${clippy.filter((c) => c.level === 'warning').length} Clippy warning(s) — review and address to improve code quality</li>` : ''}
  ${jsAudit.counts.moderate > 0 ? `<li>${jsAudit.counts.moderate} moderate JS vulnerability/vulnerabilities — schedule patch in next sprint</li>` : ''}
  <li>Add E2E tests for the recording start/stop flow to catch regressions in critical audio pipeline</li>
  <li>Consider adding performance tests for transcript rendering with large (1000+ sentence) transcripts</li>
  <li>Add contract tests for the Tauri IPC commands to document and lock the frontend↔backend API</li>
</ul>
</section>

<footer>Generated by <code>scripts/generate-audit-report.mjs</code> · Lumen</footer>
</body>
</html>`;

fs.mkdirSync(path.dirname(OUTPUT), { recursive: true });
fs.writeFileSync(OUTPUT, html, 'utf8');
console.log(`Audit report written to ${OUTPUT}`);
