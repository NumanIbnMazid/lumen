import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import type { SummaryCustomTemplate } from '../hooks/useSettings.js';
import {
  DEFAULT_SUMMARY_TEMPLATES,
  type SummaryTemplateRecord,
  buildInstructions,
  buildRecapTemplateDropdownOptions,
  isStandalonePersonalStoredTemplate,
  isTemplateValid,
  mergeBuiltinDefaultWithStoredOverride,
  normalizeRecapTemplateId,
  resolvedRecapTemplate,
  sectionGroupsAlignedWithSummary,
  templateIconEmoji,
  toStoredTemplate,
  validateTemplate,
} from './summaryTemplateCatalog.js';

describe('normalizeRecapTemplateId', () => {
  it('defaults empty to meeting', () => {
    expect(normalizeRecapTemplateId('')).toBe('meeting');
    expect(normalizeRecapTemplateId(undefined)).toBe('meeting');
  });

  it('maps mistaken backend slugs to meeting', () => {
    expect(normalizeRecapTemplateId('speechmatics')).toBe('meeting');
    expect(normalizeRecapTemplateId('SPEECHMATICS-BATCH')).toBe('meeting');
    expect(normalizeRecapTemplateId('unknown')).toBe('meeting');
    expect(normalizeRecapTemplateId('voxtral')).toBe('meeting');
    expect(normalizeRecapTemplateId('whisper')).toBe('meeting');
    expect(normalizeRecapTemplateId('Deepgram')).toBe('meeting');
  });

  it('preserves valid template ids', () => {
    expect(normalizeRecapTemplateId('daily_standup')).toBe('daily_standup');
    expect(normalizeRecapTemplateId('custom:abc')).toBe('custom:abc');
  });
});

describe('isStandalonePersonalStoredTemplate', () => {
  it('rejects sys and default-edit prefixes', () => {
    expect(isStandalonePersonalStoredTemplate('sys-x')).toBe(false);
    expect(isStandalonePersonalStoredTemplate('default-edit:meeting')).toBe(false);
  });

  it('rejects bare built-in catalog ids', () => {
    expect(isStandalonePersonalStoredTemplate('meeting')).toBe(false);
    expect(isStandalonePersonalStoredTemplate('daily_standup')).toBe(false);
  });

  it('accepts uuid-like ids', () => {
    expect(isStandalonePersonalStoredTemplate('a1b2c3')).toBe(true);
  });

  it('rejects blank', () => {
    expect(isStandalonePersonalStoredTemplate('  ')).toBe(false);
  });
});

describe('buildInstructions', () => {
  it('returns session context block when no titled sections', () => {
    expect(buildInstructions('  Context here  ', [])).toBe('Session context:\nContext here');
  });

  it('groups sections under labels', () => {
    const out = buildInstructions('', [
      { id: 'a', title: 'A', details: 'd1', group: 'G1' },
      { id: 'b', title: 'B', details: '', group: 'G1' },
      { id: 'c', title: 'C', details: '', group: 'G2' },
    ]);
    expect(out).toContain('G1:');
    expect(out).toContain('1. A — d1');
    expect(out).toContain('G2:');
    expect(out).toContain('3. C');
  });

  it('skips sections without title', () => {
    const out = buildInstructions('', [{ id: 's', title: '   ', details: 'x', group: '' }]);
    expect(out).not.toContain('x');
  });
});

describe('resolvedRecapTemplate', () => {
  it('resolves built-in meeting template', () => {
    const r = resolvedRecapTemplate('meeting', []);
    expect(r?.id).toBe('meeting');
    expect(r?.category).toBe('default');
    expect(r?.sections.length).toBeGreaterThan(0);
  });

  it('returns personal template by custom id', () => {
    const customs: SummaryCustomTemplate[] = [
      {
        id: 'tpl1',
        name: 'Mine',
        icon: 'chat',
        createdBy: 'you',
        sessionContext: 'ctx',
        sections: [{ id: 's1', title: 'T', details: '', group: '' }],
        instructions: 'do it',
      },
    ];
    const r = resolvedRecapTemplate('custom:tpl1', customs);
    expect(r?.name).toBe('Mine');
    expect(r?.category).toBe('personal');
  });

  it('returns null for missing custom', () => {
    expect(resolvedRecapTemplate('custom:missing', [])).toBeNull();
  });

  it('prefers bare stored row over legacy default-edit override', () => {
    const customs: SummaryCustomTemplate[] = [
      {
        id: 'default-edit:meeting',
        name: 'Legacy',
        icon: 'document-text',
        createdBy: 'you',
        sessionContext: 'legacy ctx',
        sections: [{ id: 's1', title: 'Legacy section', details: '', group: '' }],
        instructions: '',
      },
      {
        id: 'meeting',
        name: 'Stored',
        icon: 'rocket',
        createdBy: 'lumen',
        sessionContext: 'stored ctx',
        sections: [{ id: 's2', title: 'Stored section', details: '', group: '' }],
        instructions: '',
      },
    ];
    const r = resolvedRecapTemplate('meeting', customs);
    expect(r?.name).toBe('Stored');
    expect(r?.sections[0]?.title).toBe('Stored section');
  });
});

describe('mergeBuiltinDefaultWithStoredOverride', () => {
  const base = DEFAULT_SUMMARY_TEMPLATES.find((t) => t.id === 'meeting');
  if (!base) throw new Error('fixture: meeting template missing');

  it('keeps base sections when override has no titled sections', () => {
    const stored: SummaryCustomTemplate = {
      id: 'default-edit:meeting',
      name: '',
      icon: 'document-text',
      createdBy: 'you',
      sessionContext: '',
      sections: [{ id: 'x', title: '', details: '', group: '' }],
      instructions: '',
    };
    const m = mergeBuiltinDefaultWithStoredOverride(base, stored);
    expect(m.sections.length).toBe(base.sections.length);
  });

  it('uses override sections when titled', () => {
    const stored: SummaryCustomTemplate = {
      id: 'default-edit:meeting',
      name: 'Renamed',
      icon: 'rocket',
      createdBy: 'you',
      sessionContext: 'New ctx',
      sections: [{ id: 'a', title: 'Only', details: 'd', group: 'G' }],
      instructions: '',
    };
    const m = mergeBuiltinDefaultWithStoredOverride(base, stored);
    expect(m.name).toBe('Renamed');
    expect(m.sessionContext).toBe('New ctx');
    expect(m.sections).toHaveLength(1);
    expect(m.sections[0]?.title).toBe('Only');
  });
});

describe('sectionGroupsAlignedWithSummary', () => {
  it('pads with empty strings when template missing', () => {
    expect(sectionGroupsAlignedWithSummary('nope', [], 2)).toEqual(['', '']);
  });

  it('aligns groups from resolved template', () => {
    const g = sectionGroupsAlignedWithSummary('meeting', [], 2);
    expect(g[0]?.length).toBeGreaterThan(0);
  });
});

describe('buildRecapTemplateDropdownOptions', () => {
  it('includes all defaults as valid', () => {
    const opts = buildRecapTemplateDropdownOptions([]);
    const meeting = opts.find((o) => o.id === 'meeting');
    expect(meeting?.valid).toBe(true);
    expect(opts.length).toBeGreaterThanOrEqual(DEFAULT_SUMMARY_TEMPLATES.length);
  });

  it('lists standalone customs with incomplete marker', () => {
    const customs: SummaryCustomTemplate[] = [
      {
        id: 'u1',
        name: 'Bad',
        icon: 'document-text',
        createdBy: 'you',
        sessionContext: '',
        sections: [],
        instructions: '',
      },
    ];
    const opts = buildRecapTemplateDropdownOptions(customs);
    const c = opts.find((o) => o.id === 'custom:u1');
    expect(c?.label).toContain('incomplete');
    expect(c?.valid).toBe(false);
  });
});

describe('validateTemplate / isTemplateValid', () => {
  const valid: SummaryCustomTemplate = {
    id: 'x',
    name: 'N',
    icon: 'document-text',
    createdBy: 'you',
    sessionContext: 'ctx',
    sections: [{ id: 's', title: 'Sec', details: '', group: '' }],
    instructions: 'guide',
  };

  it('accepts complete template', () => {
    expect(validateTemplate(valid)).toEqual([]);
    expect(isTemplateValid(valid)).toBe(true);
  });

  it('reports missing fields', () => {
    const bad = { ...valid, name: '', sessionContext: '', sections: [], instructions: '' };
    const errs = validateTemplate(bad);
    expect(errs.length).toBeGreaterThanOrEqual(3);
    expect(isTemplateValid(bad)).toBe(false);
  });
});

describe('templateIconEmoji', () => {
  it('returns emoji for known id', () => {
    expect(templateIconEmoji('rocket')).toContain('🚀');
  });

  it('falls back for unknown id', () => {
    expect(templateIconEmoji('no-such-icon')).toBe('📄');
  });
});

describe('toStoredTemplate', () => {
  it('strips category and rebuilds instructions', () => {
    const first = DEFAULT_SUMMARY_TEMPLATES[0];
    if (!first) throw new Error('fixture: default templates empty');
    const rec: SummaryTemplateRecord = {
      ...first,
      category: 'default',
    };
    const st = toStoredTemplate(rec);
    expect(st.instructions.length).toBeGreaterThan(0);
    expect((st as { category?: string }).category).toBeUndefined();
  });
});

const CONTRACT_FIXTURE_PATH = join(
  dirname(fileURLToPath(import.meta.url)),
  '../../fixtures/recap-template-contract-fixtures.json'
);

type RecapContractFixtureFile = {
  sanitizeRecapTemplateId: Array<{ input: string; expected: string }>;
  buildInstructionsGolden: Array<{
    id: string;
    template: SummaryCustomTemplate;
    expected: string;
  }>;
};

describe('recap-template contract fixtures (TS vs Rust goldens)', () => {
  const fixtures = JSON.parse(
    readFileSync(CONTRACT_FIXTURE_PATH, 'utf8')
  ) as RecapContractFixtureFile;

  it('normalizeRecapTemplateId matches shared JSON rows', () => {
    for (const row of fixtures.sanitizeRecapTemplateId) {
      expect(normalizeRecapTemplateId(row.input)).toBe(row.expected);
    }
  });

  it('buildInstructions matches shared JSON goldens', () => {
    for (const row of fixtures.buildInstructionsGolden) {
      const { sessionContext, sections } = row.template;
      expect(buildInstructions(sessionContext, sections)).toBe(row.expected);
    }
  });
});
