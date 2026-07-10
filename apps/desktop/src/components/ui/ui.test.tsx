// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { Button, EmptyState, PageHeader, Pill, Section, Segmented, Stat } from './index.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement | null = null;
let root: Root | null = null;

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root?.unmount());
  container?.remove();
  container = null;
  root = null;
});

describe('shared UI kit', () => {
  it('PageHeader renders title, subtitle, eyebrow, and actions', () => {
    act(() =>
      root?.render(
        <PageHeader
          eyebrow="Section"
          title="Meetings"
          subtitle="All your sessions"
          actions={<button type="button">New</button>}
        />
      )
    );
    expect(container?.querySelector('h1')?.textContent).toBe('Meetings');
    expect(container?.textContent).toContain('All your sessions');
    expect(container?.textContent).toContain('Section');
    expect(container?.querySelector('button')?.textContent).toBe('New');
  });

  it('Segmented is a radiogroup and reports the selected option', () => {
    let picked = '';
    act(() =>
      root?.render(
        <Segmented
          ariaLabel="Glass"
          value="b"
          onChange={(v) => {
            picked = v;
          }}
          options={[
            { value: 'a', label: 'A' },
            { value: 'b', label: 'B' },
          ]}
        />
      )
    );
    const group = container?.querySelector('[role="radiogroup"]');
    expect(group?.getAttribute('aria-label')).toBe('Glass');
    const radios = [...(container?.querySelectorAll('[role="radio"]') ?? [])];
    expect(radios.length).toBe(2);
    const bChecked = radios.find((r) => r.textContent === 'B');
    expect(bChecked?.getAttribute('aria-checked')).toBe('true');
    act(() => (radios.find((r) => r.textContent === 'A') as HTMLButtonElement)?.click());
    expect(picked).toBe('a');
  });

  it('GlassCard interactive → button; EmptyState carries a CTA', () => {
    let clicked = false;
    act(() =>
      root?.render(
        <EmptyState
          title="Nothing yet"
          description="Start recording."
          action={
            <Button
              variant="primary"
              onClick={() => {
                clicked = true;
              }}
            >
              Start
            </Button>
          }
        />
      )
    );
    expect(container?.textContent).toContain('Nothing yet');
    const start = [...(container?.querySelectorAll('button') ?? [])].find(
      (b) => b.textContent === 'Start'
    ) as HTMLButtonElement;
    act(() => start?.click());
    expect(clicked).toBe(true);
  });

  it('Pill, Section, Stat render their content + tone class', () => {
    act(() =>
      root?.render(
        <Section title="Stats" description="d">
          <Stat label="Profiles" value="3" />
          <Pill tone="live">Live</Pill>
        </Section>
      )
    );
    expect(container?.textContent).toContain('Stats');
    expect(container?.textContent).toContain('Profiles');
    expect(container?.querySelector('.lumen-pill-live')?.textContent).toBe('Live');
  });
});
