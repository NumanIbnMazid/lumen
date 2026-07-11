import { describe, expect, it } from 'vitest';
import { componentTone, overallHealthTone } from './health-view.js';

describe('overallHealthTone', () => {
  it('maps ok→success, degraded→danger, unknown→neutral', () => {
    expect(overallHealthTone('ok')).toBe('success');
    expect(overallHealthTone('degraded')).toBe('danger');
    expect(overallHealthTone('weird')).toBe('neutral');
  });
});

describe('componentTone', () => {
  it('greens ok/configured, reds error, ambers missing, else neutral', () => {
    expect(componentTone('ok')).toBe('success');
    expect(componentTone('configured')).toBe('success');
    expect(componentTone('error')).toBe('danger');
    expect(componentTone('missing')).toBe('warn');
    expect(componentTone('anything')).toBe('neutral');
  });
});
