import { describe, expect, it } from 'vitest';
import { createSingleFlight } from './singleFlight.js';

describe('createSingleFlight (LUM-0101 recap regenerate re-entrancy)', () => {
  it('lets only the first claim through until released', () => {
    const gate = createSingleFlight();
    expect(gate.active).toBe(false);
    // First claim wins.
    expect(gate.claim()).toBe(true);
    expect(gate.active).toBe(true);
    // Simulates a hard double-click landing before React disables the button:
    // the second (and third) handler is rejected, so `generate_summary` fires once.
    expect(gate.claim()).toBe(false);
    expect(gate.claim()).toBe(false);
  });

  it('re-arms after release so the next action can run', () => {
    const gate = createSingleFlight();
    expect(gate.claim()).toBe(true);
    gate.release();
    expect(gate.active).toBe(false);
    expect(gate.claim()).toBe(true); // a later, deliberate Regenerate still works
  });

  it('release is idempotent', () => {
    const gate = createSingleFlight();
    gate.claim();
    gate.release();
    gate.release(); // no throw, stays free
    expect(gate.active).toBe(false);
    expect(gate.claim()).toBe(true);
  });
});
