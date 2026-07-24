/** Single-document recap: `#` title, optional grouped `##` categories + `###` sections, or flat `##` sections, optional `## Actions`. */

export const RECAP_LAYOUT_GROUPED_MARKER = '<!-- lumen:recap:grouped -->';

export type SummaryParsed = {
  title: string;
  sections: { title: string; content: string }[];
  actionItems: string[];
};

export type SummarySectionInput = {
  title: string;
  content: string;
  /** Template bucket — when set on any section, recap renders `## group` then `### title` bodies. */
  group?: string;
};

function isH2(line: string): boolean {
  return line.startsWith('## ') && !line.startsWith('### ');
}

function isH3(line: string): boolean {
  return line.startsWith('### ') && !line.startsWith('#### ');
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

function isTemplateActionSection(title: string): boolean {
  // Only the canonical generic Actions block is duplicated by the structured
  // `actionItems` array. Purpose-specific sections such as Commitments,
  // Experiments, or Mutual next steps carry template-specific meaning and
  // must remain in the document.
  return title.trim().toLocaleLowerCase() === 'actions';
}

function contentWithoutLeadingHeading(content: string): string {
  // Section hierarchy belongs to the document builder. Some providers still
  // return a Markdown heading as the first line of a section body, which creates
  // a confusing third, often synonymous label (for example Decisions → Key
  // decisions). Keep the body while removing that provider-authored wrapper.
  return content.replace(/^\s{0,3}#{1,6}\s+[^\n]+\n+/, '').trimStart();
}

/** True when plain text matches the fixed "Actions" section heading (`## Actions` block). */
export function isSpecialActionsHeadingText(lowerTrimmed: string): boolean {
  return ACTIONS_HEADING.has(lowerTrimmed);
}

/** Collect lines until the next `##` / `###` heading at document structure level. */
function collectBodyUntilHeading(
  lines: string[],
  start: number
): { body: string; nextIndex: number } {
  const body: string[] = [];
  let i = start;
  while (i < lines.length) {
    const line = lines[i] ?? '';
    if (isH2(line) || isH3(line)) {
      break;
    }
    body.push(line);
    i++;
  }
  return { body: body.join('\n').trimEnd(), nextIndex: i };
}

export function buildDocumentMarkdown(summary: {
  title: string;
  sections: SummarySectionInput[];
  actionItems: string[];
}): string {
  const sections = summary.sections.filter((section) => !isTemplateActionSection(section.title));
  const hasGroups = sections.some((s) => (s.group ?? '').trim().length > 0);

  let middle = '';
  if (!hasGroups) {
    const parts: string[] = [];
    for (const s of sections) {
      parts.push(`## ${s.title}\n\n${contentWithoutLeadingHeading(s.content)}`);
    }
    middle = parts.join('\n\n');
  } else {
    const chunks: string[] = [RECAP_LAYOUT_GROUPED_MARKER];
    let i = 0;
    while (i < sections.length) {
      const g = (sections[i]?.group ?? '').trim() || 'General';
      chunks.push(`## ${g}`);
      const groupStart = i;
      let groupEnd = i;
      while (groupEnd < sections.length) {
        const candidate = sections[groupEnd];
        const candidateGroup = (candidate?.group ?? '').trim() || 'General';
        if (candidateGroup !== g) break;
        groupEnd++;
      }
      while (i < sections.length) {
        const s = sections[i];
        if (!s) break;
        const sg = (s.group ?? '').trim() || 'General';
        if (sg !== g) break;
        const body = contentWithoutLeadingHeading(s.content);
        const groupAlreadyNamesOnlySection =
          groupEnd - groupStart === 1 &&
          s.title.trim().toLocaleLowerCase() === g.toLocaleLowerCase();
        chunks.push((groupAlreadyNamesOnlySection ? body : `### ${s.title}\n\n${body}`).trimEnd());
        i++;
      }
    }
    middle = chunks.join('\n\n');
  }

  let t = `# ${summary.title}\n\n${middle}`;
  if (summary.actionItems.length) {
    t += '\n\n## Actions\n\n';
    for (const a of summary.actionItems) t += `- ${a}\n`;
    t += '\n';
  }
  return `${t.trimEnd()}\n`;
}

/** `##` / `###` headings used for scroll-to-section; excludes trailing Actions. Prefer `###` when recap is grouped. */
export function recapSectionHeadingElements(editorRootEl: HTMLElement | null): HTMLElement[] {
  if (!editorRootEl) return [];
  const h3 = Array.from(editorRootEl.querySelectorAll<HTMLElement>('h3'));
  if (h3.length > 0) {
    return h3;
  }
  const h2 = Array.from(editorRootEl.querySelectorAll<HTMLElement>('h2'));
  if (h2.length === 0) return [];
  const last = h2[h2.length - 1];
  if (!last) return h2;
  const te = last.textContent?.trim().toLowerCase() ?? '';
  if (isSpecialActionsHeadingText(te)) {
    return h2.slice(0, -1);
  }
  return h2;
}

function parseGroupedBody(lines: string[], startIdx: number): SummaryParsed {
  const sections: { title: string; content: string }[] = [];
  const actionItems: string[] = [];
  let i = startIdx;

  while (i < lines.length) {
    const line = lines[i] ?? '';
    if (!line.trim()) {
      i++;
      continue;
    }

    if (!isH2(line)) {
      i++;
      continue;
    }

    const h2Title = line.slice(3).trim();
    const low = h2Title.toLowerCase();
    i++;

    if (isSpecialActionsHeadingText(low)) {
      const rest = lines.slice(i);
      for (const item of parseActionBullets(rest)) {
        if (item) actionItems.push(item);
      }
      break;
    }

    while (i < lines.length) {
      const ln = lines[i] ?? '';
      if (!ln.trim()) {
        i++;
        continue;
      }
      if (isH2(ln)) {
        break;
      }
      if (!isH3(ln)) {
        i++;
        continue;
      }
      const secTitle = ln.slice(4).trim() || `Section ${sections.length + 1}`;
      i++;
      const { body, nextIndex } = collectBodyUntilHeading(lines, i);
      i = nextIndex;
      sections.push({ title: secTitle, content: body });
    }
  }

  return { title: '', sections, actionItems };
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

  const flatRestStart = i;
  let groupMarkerAt = -1;
  for (let j = i; j < Math.min(lines.length, i + 6); j++) {
    const L = (lines[j] ?? '').trim();
    if (L === RECAP_LAYOUT_GROUPED_MARKER.trim()) {
      groupMarkerAt = j;
      break;
    }
  }

  if (groupMarkerAt >= 0) {
    let j = groupMarkerAt + 1;
    while (j < lines.length && (lines[j]?.trim() ?? '') === '') j++;
    const grouped = parseGroupedBody(lines, j);
    return {
      title: title || 'Meeting summary',
      sections: grouped.sections,
      actionItems: grouped.actionItems,
    };
  }

  const sections: { title: string; content: string }[] = [];
  const actionItems: string[] = [];
  i = flatRestStart;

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
