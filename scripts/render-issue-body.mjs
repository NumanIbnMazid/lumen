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

export function renderIssueBody(file, branch = 'redesign/phase-2') {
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
  const story = ((S['user stories'] || '').split('\n').find((l) => /^-\s/.test(l)) || '')
    .replace(/^-\s*/, '')
    .trim();
  const inScope = sub(S.scope || '', 'in scope');
  const outScope = sub(S.scope || '', 'out of scope');
  const accept = S['acceptance criteria'] || '';
  const verify = S.verification || '';
  const risks = S['risks / edge cases'] || S.risks || '';
  const context = problem.split('\n\n')[0].replace(/\n/g, ' ').trim();

  return `> **${lum}** · \`${track}\` · **${priority}** · Owner: ${owner}
> **Context —** ${context}

${story ? `**User story**\n${story}\n\n` : ''}---

### Scope
**In**
${inScope || '_See canonical ticket._'}

**Out**
${outScope || '_Nothing beyond genuinely unrelated work._'}

### Acceptance criteria
${accept || '_See canonical ticket._'}

### Verification
${verify || '_See canonical ticket._'}
${risks ? `\n### Risks / edge cases\n${risks}\n` : ''}
### Dependencies & links
${related ? `- Related: ${related}` : '- Related: —'}

---
<sub>Canonical ticket (source of truth): [\`${repoRel}\`](https://github.com/${REPO}/blob/${branch}/${repoRel}) — edit the markdown, then re-sync this issue.</sub>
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
