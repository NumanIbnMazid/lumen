#!/usr/bin/env node
// LUM-0044 — render a canonical repo ticket into a standard, self-contained
// GitHub issue body (not a pointer). Keeps issues actionable without opening
// the repo; footer links back to the source of truth.
//
// Usage:
//   node scripts/render-issue-body.mjs docs/project/tickets/<track>/LUM-####-*.md [branch]
//   # then: gh issue edit <n> --body-file <(node scripts/render-issue-body.mjs <file>)
//
// Bulk re-sync (open issues → bodies + labels):
//   for f in docs/project/tickets/**/LUM-*.md; do
//     n=$(gh issue list --search "$(basename $f | grep -oE 'LUM-[0-9]{4}')" --json number -q '.[0].number')
//     [ -n "$n" ] && gh issue edit "$n" --body-file <(node scripts/render-issue-body.mjs "$f")
//   done

import { readFileSync } from 'node:fs';

const REPO = 'NumanIbnMazid/lumen';

function firstListItem(text) {
  const lines = text.split('\n');
  const start = lines.findIndex((line) => /^-\s+\S/.test(line));
  if (start === -1) return '';

  const parts = [lines[start].replace(/^-\s+/, '').trim()];
  for (const line of lines.slice(start + 1)) {
    if (/^-\s+\S/.test(line) || /^#{1,6}\s/.test(line)) break;
    if (line.trim()) parts.push(line.trim());
  }
  return parts.join(' ');
}

export function renderIssueBody(file, branch = 'main') {
  const repoRel = file.replace(/^.*\/(docs\/project\/tickets\/)/, '$1');
  const src = readFileSync(file, 'utf8').replace(/\r/g, '');
  // LUM id comes from the FILENAME — some older tickets have "# LUM — Title"
  // with the number stripped from the H1.
  const lum = (file.match(/LUM-\d{4}/) || [])[0] || '';
  const meta = (k) =>
    (src.match(new RegExp(`^\\*\\*${k}:\\*\\*\\s*(.+)$`, 'm')) || [])[1]?.trim() || '';
  const track = meta('Track').split('|')[0].trim();
  const priority = (meta('Priority').match(/P\d/) || [])[0] || '';
  const owner = meta('Owner') || 'Unassigned';
  const status = meta('Status') || 'Unknown';
  const updated = meta('Updated');
  const related = meta('Related');

  const S = {};
  for (const p of `\n${src}`.split(/\n## /).slice(1)) {
    const nl = p.indexOf('\n');
    S[p.slice(0, nl).trim().toLowerCase()] = p.slice(nl + 1).trim();
  }
  const sub = (text, name) => {
    for (const p of `\n${text}`.split(/\n### /).slice(1)) {
      const nl = p.indexOf('\n');
      if (p.slice(0, nl).trim().toLowerCase() === name) return p.slice(nl + 1).trim();
    }
    return '';
  };
  const problem = S.problem || '';
  const goals = S.goals || '';
  const story = firstListItem(S['user stories'] || '');
  const inScope = sub(S.scope || '', 'in scope');
  const outScope = sub(S.scope || '', 'out of scope');
  const accept = S['acceptance criteria'] || '';
  const verify = S.verification || '';
  const risks = S['risks / edge cases'] || S.risks || '';
  const ownerDecision = S['owner review / decision'] || '';
  const context = problem.replace(/\n(?![-*]\s)/g, ' ').trim();

  return `# ${lum}

> **Status:** ${status} · **Priority:** ${priority} · **Track:** ${track} · **Owner:** ${owner}${updated ? ` · **Updated:** ${updated}` : ''}

## Why this matters

${context || '_See the canonical ticket for context._'}
${goals ? `\n## What good looks like\n\n${goals}\n` : ''}
${story ? `\n## A user-level example\n\n${story}\n` : ''}
## Work included

### In scope
${inScope || '_See canonical ticket._'}

### Out of scope
${outScope || '_Nothing beyond genuinely unrelated work._'}

## How we will know it is complete

${accept || '_See canonical ticket._'}

## Verification

${verify || '_See canonical ticket._'}
${ownerDecision ? `\n## Owner review / decision\n\n${ownerDecision}\n` : ''}
${risks ? `\n## Risks and edge cases\n\n${risks}\n` : ''}
## Related work

${related ? `- Related: ${related}` : '- Related: —'}

---
<sub>The local ticket is the detailed source of truth: [\`${repoRel}\`](https://github.com/${REPO}/blob/${branch}/${repoRel}). Update it first, then keep this issue and the Project item in sync.</sub>
`;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const file = process.argv[2];
  if (!file) {
    process.stderr.write('usage: render-issue-body.mjs <ticket.md> [branch]\n');
    process.exit(1);
  }
  process.stdout.write(renderIssueBody(file, process.argv[3]));
}
