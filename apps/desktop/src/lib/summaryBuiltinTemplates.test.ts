import { describe, expect, it } from 'vitest';
import { SUMMARY_BUILTIN_TEMPLATE_OPTIONS } from './summaryBuiltinTemplates.js';

describe('SUMMARY_BUILTIN_TEMPLATE_OPTIONS', () => {
  it('has unique ids', () => {
    const ids = SUMMARY_BUILTIN_TEMPLATE_OPTIONS.map((o) => o.id);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it('has non-empty labels', () => {
    for (const o of SUMMARY_BUILTIN_TEMPLATE_OPTIONS) {
      expect(o.label.trim().length).toBeGreaterThan(0);
    }
  });

  it('includes core meeting shapes', () => {
    const ids = SUMMARY_BUILTIN_TEMPLATE_OPTIONS.map((o) => o.id);
    expect(ids).toContain('smart_recap');
    expect(ids).toContain('team_sync');
    expect(ids).toContain('candidate_interview');
  });
});
