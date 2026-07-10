// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { SpeakerAvatar, speakerInitials } from './SpeakerAvatar.js';

describe('speakerInitials', () => {
  it('uses the number for "Speaker N"', () => {
    expect(speakerInitials('Speaker 3')).toBe('3');
    expect(speakerInitials('Speaker 12')).toBe('12');
  });
  it('uses first+last initial for full names', () => {
    expect(speakerInitials('Rashid Khan')).toBe('RK');
    expect(speakerInitials('  nadia   akter  ')).toBe('NA');
  });
  it('uses the first two letters for a single name', () => {
    expect(speakerInitials('Rashid')).toBe('RA');
  });
  it('never returns empty', () => {
    expect(speakerInitials('   ')).toBe('?');
  });
});

describe('SpeakerAvatar', () => {
  let container: HTMLDivElement | null = null;
  let root: Root | null = null;
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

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

  it('renders the speaker initials', () => {
    act(() => root?.render(<SpeakerAvatar name="Rashid Khan" speakerId="a" order={['a', 'b']} />));
    expect(container?.textContent).toBe('RK');
    const el = container?.querySelector('.lumen-speaker-avatar');
    expect(el).not.toBeNull();
  });

  it('omits the identity dot when no status is given', () => {
    act(() => root?.render(<SpeakerAvatar name="Rashid Khan" speakerId="a" order={['a']} />));
    expect(container?.querySelector('[data-identity-status]')).toBeNull();
  });

  it('surfaces the identity status as a labelled corner dot', () => {
    act(() =>
      root?.render(<SpeakerAvatar name="Speaker 2" speakerId="a" order={['a']} status="auto" />)
    );
    const wrap = container?.querySelector('[data-identity-status]');
    expect(wrap?.getAttribute('data-identity-status')).toBe('auto');
    // Recognised = auto; hover title mirrors the legend vocabulary.
    expect(wrap?.getAttribute('title')).toBe('Recognised');
    // Avatar text is preserved; the dot is decorative (aria-hidden).
    expect(container?.textContent).toBe('2');
  });
});
