// @vitest-environment happy-dom
import type { ConversationAnalytics } from '@lumen/core';
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { buildSpeakerNameMap } from '../hooks/useSpeakers.js';
import {
  ConversationAnalyticsPanel,
  conversationInsightSpeakerName,
} from './ConversationAnalyticsPanel.js';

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

const twoSpeakers: ConversationAnalytics = {
  totalTalkTimeMs: 4000,
  speakerCount: 2,
  interruptionCount: 1,
  speakers: [
    {
      speakerId: 'host',
      talkTimeMs: 3000,
      talkTimeShare: 0.75,
      turnCount: 2,
      longestMonologueMs: 3000,
      questionCount: 0,
      wordCount: 5,
      interruptionsMade: 0,
    },
    {
      speakerId: 'guest',
      talkTimeMs: 1000,
      talkTimeShare: 0.25,
      turnCount: 1,
      longestMonologueMs: 1000,
      questionCount: 1,
      wordCount: 2,
      interruptionsMade: 1,
    },
  ],
};

describe('ConversationAnalyticsPanel', () => {
  it('renders resolved names, talk-time share, and the summary line', () => {
    act(() =>
      root?.render(
        <ConversationAnalyticsPanel
          analytics={twoSpeakers}
          nameFor={(id) => (id === 'host' ? 'Alice' : 'Bob')}
        />
      )
    );
    const text = container?.textContent ?? '';
    expect(text).toContain('Alice');
    expect(text).toContain('75%');
    expect(text).toContain('Bob');
    expect(text).toContain('25%');
    expect(text).toContain('2 speakers');
    expect(text).toContain('1 interruption');
    expect(text).toContain('1 question');
  });

  it('opens from its toolbar button and closes on Escape or a click elsewhere', () => {
    // LUM-0302: the insights are a button in the transcript's toolbar row, not a row of their own.
    act(() =>
      root?.render(
        <ConversationAnalyticsPanel
          analytics={twoSpeakers}
          nameFor={(id) => (id === 'host' ? 'Alice' : 'Bob')}
        />
      )
    );
    const button = container?.querySelector('button');
    const panel = container?.querySelector<HTMLElement>('[aria-label="Conversation insights"]');
    if (!button || !panel) throw new Error('insights missing');
    expect(button.textContent).toContain('Insights');
    expect(button.getAttribute('title')).toBe('2 speakers · 1 interruption');
    expect(button.getAttribute('aria-controls')).toBe(panel.id);
    expect(button.getAttribute('aria-expanded')).toBe('false');
    expect(panel.hidden).toBe(true);

    act(() => button.click());
    expect(button.getAttribute('aria-expanded')).toBe('true');
    expect(panel.hidden).toBe(false);

    act(() => {
      button.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    });
    expect(panel.hidden).toBe(true);

    act(() => button.click());
    expect(panel.hidden).toBe(false);
    act(() => {
      document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    });
    expect(panel.hidden).toBe(true);

    // A click inside the panel keeps it open.
    act(() => button.click());
    act(() => {
      panel.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    });
    expect(panel.hidden).toBe(false);
  });

  it('closes on Escape even when a mouse click left focus outside it', () => {
    // The macOS web view does not focus a clicked button, so Escape arrives at the page.
    act(() =>
      root?.render(
        <ConversationAnalyticsPanel
          analytics={twoSpeakers}
          nameFor={(id) => (id === 'host' ? 'Alice' : 'Bob')}
        />
      )
    );
    const button = container?.querySelector('button');
    const panel = container?.querySelector<HTMLElement>('[aria-label="Conversation insights"]');
    if (!button || !panel) throw new Error('insights missing');
    act(() => button.click());
    (document.activeElement as HTMLElement | null)?.blur();
    act(() => {
      document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    });
    expect(panel.hidden).toBe(true);
  });

  it('bounds the panel height so a long speaker list scrolls', () => {
    act(() =>
      root?.render(<ConversationAnalyticsPanel analytics={twoSpeakers} nameFor={(id) => id} />)
    );
    const panel = container?.querySelector<HTMLElement>('[aria-label="Conversation insights"]');
    expect(panel?.className).toContain('overflow-y-auto');
    expect(panel?.className).toMatch(/max-h-/);
  });

  it('renders nothing when nobody has spoken', () => {
    act(() =>
      root?.render(
        <ConversationAnalyticsPanel
          analytics={{ totalTalkTimeMs: 0, speakerCount: 0, speakers: [], interruptionCount: 0 }}
          nameFor={(id) => id}
        />
      )
    );
    expect(container?.textContent).toBe('');
  });

  it('never exposes a raw-label echo through post-meeting insights', () => {
    const safeMap = buildSpeakerNameMap([
      {
        id: 'durable-anonymous',
        meeting_id: 'meeting-1',
        label: 'provider-speaker-7',
        name: ' Provider-Speaker-7 ',
        match_source: 'local_acoustic',
      },
    ]);
    const analytics: ConversationAnalytics = {
      totalTalkTimeMs: 1_000,
      speakerCount: 1,
      interruptionCount: 0,
      speakers: [
        {
          speakerId: 'durable-anonymous',
          talkTimeMs: 1_000,
          talkTimeShare: 1,
          turnCount: 1,
          longestMonologueMs: 1_000,
          questionCount: 0,
          wordCount: 2,
          interruptionsMade: 0,
        },
      ],
    };

    act(() =>
      root?.render(
        <ConversationAnalyticsPanel
          analytics={analytics}
          nameFor={(id) => conversationInsightSpeakerName(id, safeMap, ['durable-anonymous'])}
        />
      )
    );

    const insights = container?.querySelector('[aria-label="Conversation insights"]');
    expect(insights?.textContent).toContain('Speaker 1');
    expect(insights?.textContent?.toLowerCase()).not.toContain('provider-speaker-7');
  });
});
