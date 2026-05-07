/** Single-document recap format: `#` title, `##` sections, optional `## Actions` bullet list. */

export type SummaryParsed = {
  title: string;
  sections: { title: string; content: string }[];
  actionItems: string[];
};

type SectionLite = {
  title: string;
  content: string;
};

export function buildDocumentMarkdown(summary: {
  title: string;
  sections: SectionLite[];
  actionItems: string[];
}): string {
  let t = `# ${summary.title}\n\n`;
  for (const s of summary.sections) {
    t += `## ${s.title}\n\n${s.content}\n\n`;
  }
  if (summary.actionItems.length) {
    t += '## Actions\n\n';
    for (const a of summary.actionItems) t += `- ${a}\n`;
    t += '\n';
  }
  return `${t.trimEnd()}\n`;
}

function isH2(line: string): boolean {
  return line.startsWith('## ') && !line.startsWith('### ');
}

function parseActionBullets(bodyLines: string[]): string[] {
  const out: string[] = [];
  for (const bl of bodyLines) {
    const m = bl.match(/^\s*[-*]\s+(?:\[[ xX]\]\s*)?(.*)$/);
    const item = m?.[1]?.trim();
    if (item) out.push(item);
  }
  return out;
}

const ACTIONS_HEADING = new Set(['actions', 'action items', 'action item', 'next steps']);

/** True when plain text matches the fixed "Actions" section heading (`## Actions` block). */
export function isSpecialActionsHeadingText(lowerTrimmed: string): boolean {
  return ACTIONS_HEADING.has(lowerTrimmed);
}

/** `##` headings in the recap editor that map to numbered section tools (excludes trailing Actions). */
export function recapSectionHeadingElements(editorRootEl: HTMLElement | null): HTMLElement[] {
  if (!editorRootEl) return [];
  const h2 = Array.from(editorRootEl.querySelectorAll<HTMLElement>('h2'));
  if (h2.length === 0) return [];
  const last = h2[h2.length - 1];
  if (!last) return h2;
  const t = last.textContent?.trim().toLowerCase() ?? '';
  if (isSpecialActionsHeadingText(t)) {
    return h2.slice(0, -1);
  }
  return h2;
}

export function parseSummaryMarkdown(md: string): SummaryParsed {
  const lines = md.replace(/\r\n/g, '\n').split('\n');
  let title = '';
  let i = 0;
  const firstLine = lines[0];
  if (firstLine?.startsWith('# ')) {
    title = firstLine.slice(2).trim();
    i = 1;
    while (i < lines.length && (lines[i]?.trim() ?? '') === '') i++;
  }
  if (!title) title = 'Meeting summary';

  const sections: { title: string; content: string }[] = [];
  const actionItems: string[] = [];

  const preamble: string[] = [];
  while (i < lines.length && !isH2(lines[i] ?? '')) {
    preamble.push(lines[i] ?? '');
    i++;
  }
  const preambleText = preamble.join('\n').trimEnd();

  while (i < lines.length) {
    const line = lines[i];
    if (line === undefined || !isH2(line)) {
      i++;
      continue;
    }
    const secTitle = line.slice(3).trim();
    i++;
    const body: string[] = [];
    while (i < lines.length && !isH2(lines[i] ?? '')) {
      body.push(lines[i] ?? '');
      i++;
    }
    const content = body.join('\n').trimEnd();
    if (isSpecialActionsHeadingText(secTitle.toLowerCase())) {
      for (const item of parseActionBullets(body)) {
        if (item) actionItems.push(item);
      }
    } else {
      const t = secTitle || `Section ${sections.length + 1}`;
      sections.push({ title: t, content });
    }
  }

  if (sections.length === 0) {
    const fallback = preambleText || md.replace(/\r\n/g, '\n').trim();
    if (fallback) {
      sections.push({ title: 'Notes', content: fallback });
    } else {
      sections.push({ title: 'Notes', content: '' });
    }
  } else if (preambleText.length > 0) {
    const first = sections[0];
    if (first) {
      sections[0] = {
        title: first.title,
        content: first.content ? `${preambleText}\n\n${first.content}` : preambleText,
      };
    }
  }

  return { title: title || 'Meeting summary', sections, actionItems };
}
