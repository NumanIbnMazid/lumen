// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { PulseTranscriptPanel } from './PulseTranscriptPanel.js';

vi.mock('../hooks/useTranscript.js', () => ({
  useTranscriptFinals: () => [],
  useTranscriptPartial: () => null,
}));

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const CLIENT_HEIGHT = 300;

let container: HTMLDivElement;
let root: Root;
let clockMs: number;
let scrollHeight: number;

beforeEach(() => {
  clockMs = 1_000;
  scrollHeight = 1_000;
  vi.spyOn(Date, 'now').mockImplementation(() => clockMs);
  vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation((callback) => {
    callback(clockMs);
    return 1;
  });
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.restoreAllMocks();
});

async function renderPanel(): Promise<HTMLDivElement> {
  await act(async () =>
    root.render(
      <PulseTranscriptPanel
        meetingId="follow-meeting"
        showRecordingChrome
        expandedWindowHeight={480}
      />
    )
  );
  const scroller = container.querySelector<HTMLDivElement>('.pulse-live-captions');
  if (!scroller) throw new Error('Pulse captions scroller missing');
  Object.defineProperties(scroller, {
    clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
    scrollHeight: { configurable: true, get: () => scrollHeight },
  });
  scroller.scrollTop = scrollHeight - CLIENT_HEIGHT;
  return scroller;
}

function jumpPillVisible(): boolean {
  const pill = Array.from(container.querySelectorAll('button')).find((button) =>
    button.textContent?.includes('Jump to bottom')
  );
  if (!pill) throw new Error('jump pill missing');
  return !pill.classList.contains('hidden');
}

async function listChanges(scroller: HTMLDivElement): Promise<void> {
  // Wait for mutation delivery, not a timer that can race the DOM emulator's queue.
  await new Promise<void>((resolve) => {
    const observer = new MutationObserver(() => {
      observer.disconnect();
      resolve();
    });
    observer.observe(scroller, { childList: true });
    scroller.appendChild(document.createElement('p'));
  });
}

function scrollTo(scroller: HTMLDivElement, top: number): void {
  clockMs += 1_000;
  scroller.scrollTop = top;
  act(() => {
    scroller.dispatchEvent(new Event('scroll'));
  });
}

it('keeps following when a committed caption shrinks and regrows the list (LUM-0294)', async () => {
  const scroller = await renderPanel();
  expect(jumpPillVisible()).toBe(false);

  // The measured sequence: the list changed, WebKit clamped the view 106 px
  // up, and the scroll event arrived with nobody touching anything.
  await listChanges(scroller);
  scrollHeight = 1_024;
  scrollTo(scroller, 1_024 - CLIENT_HEIGHT - 106);

  expect(jumpPillVisible()).toBe(false);
  // …and the view is put back on the newest line instead of waiting.
  expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
});

it('still stops following when the reader scrolls up', async () => {
  const scroller = await renderPanel();
  await listChanges(scroller);
  scroller.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', bubbles: true }));
  scrollTo(scroller, 400);

  expect(jumpPillVisible()).toBe(true);
  expect(scroller.scrollTop).toBe(400);

  // Returning to the bottom follows again.
  scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
  expect(jumpPillVisible()).toBe(false);
});

it('honours a scroll with no input while the list is quiet', async () => {
  const scroller = await renderPanel();
  scrollTo(scroller, 300);

  expect(jumpPillVisible()).toBe(true);
  expect(scroller.scrollTop).toBe(300);
});

it('keeps following after Space on an unrelated button (a key that does not scroll the list)', async () => {
  const scroller = await renderPanel();
  const button = document.createElement('button');
  document.body.appendChild(button);
  try {
    button.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
    await listChanges(scroller);
    scrollHeight = 1_024;
    // Within the second a real scroll key would count, the committed caption's
    // clamp arrives.
    clockMs += 200;
    scroller.scrollTop = 1_024 - CLIENT_HEIGHT - 106;
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });

    expect(jumpPillVisible()).toBe(false);
    expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
  } finally {
    button.remove();
  }
});

it('brings the newest line back after a list change no caption announces', async () => {
  const scroller = await renderPanel();
  // A speaker label arrives on a line and the list grows 35 px; no partial,
  // no new final, so nothing else would follow.
  scrollHeight += 35;
  await listChanges(scroller);
  expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
});

it('leaves a reader who scrolled up where they are when the list changes', async () => {
  const scroller = await renderPanel();
  scroller.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', bubbles: true }));
  scrollTo(scroller, 400);
  expect(jumpPillVisible()).toBe(true);
  scrollHeight += 35;
  await listChanges(scroller);
  expect(scroller.scrollTop).toBe(400);
});

it('keeps following after the reader scrolls back down to the newest line', async () => {
  const scroller = await renderPanel();
  // At the bottom the reader scrolls down, or a trackpad's momentum carries on
  // after reaching it: nothing moves.
  act(() => {
    scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: 30, bubbles: true }));
  });
  document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true }));
  // Within that second, the next committed caption's layout move.
  await listChanges(scroller);
  scrollHeight = 1_024;
  clockMs += 200;
  scroller.scrollTop = 1_024 - CLIENT_HEIGHT - 106;
  act(() => {
    scroller.dispatchEvent(new Event('scroll'));
  });

  expect(jumpPillVisible()).toBe(false);
  expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
});

it('leaves a reader who scrolls up before a queued follow runs where they are', async () => {
  const frames: FrameRequestCallback[] = [];
  vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation((callback) => {
    frames.push(callback);
    return frames.length;
  });
  const runFrames = () => {
    for (let i = 0; i < 3; i++) {
      const batch = frames.splice(0);
      act(() => {
        for (const callback of batch) callback(clockMs);
      });
    }
  };
  const scroller = await renderPanel();
  runFrames();
  clockMs += 1_000;
  // A caption commits; its layout move queues a follow two frames out.
  await listChanges(scroller);
  scrollHeight = 1_024;
  scroller.scrollTop = 1_024 - CLIENT_HEIGHT - 106;
  act(() => {
    scroller.dispatchEvent(new Event('scroll'));
  });
  // Before those frames run, the reader presses Page Up.
  document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', bubbles: true }));
  const readerAt = scroller.scrollTop - 300;
  scroller.scrollTop = readerAt;
  act(() => {
    scroller.dispatchEvent(new Event('scroll'));
  });
  expect(jumpPillVisible()).toBe(true);

  runFrames();
  expect(scroller.scrollTop).toBe(readerAt);
  expect(jumpPillVisible()).toBe(true);
});

it('forgets a wheel from just before "Jump to bottom" is pressed', async () => {
  const scroller = await renderPanel();
  act(() => {
    scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -300, bubbles: true }));
  });
  scrollTo(scroller, 400);
  expect(jumpPillVisible()).toBe(true);

  // Within the same second the reader presses the pill; the smooth scroll's
  // own events arrive half way down.
  const pill = Array.from(container.querySelectorAll('button')).find((button) =>
    button.textContent?.includes('Jump to bottom')
  );
  act(() => pill?.click());
  clockMs += 100;
  scroller.scrollTop = 550;
  act(() => {
    scroller.dispatchEvent(new Event('scroll'));
  });
  expect(jumpPillVisible()).toBe(false);

  // The jump lands; the next caption's layout move is still followed.
  scroller.scrollTop = scrollHeight - CLIENT_HEIGHT;
  clockMs += 1_000;
  await listChanges(scroller);
  scrollHeight = 1_024;
  scrollTo(scroller, 1_024 - CLIENT_HEIGHT - 106);
  expect(jumpPillVisible()).toBe(false);
  expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
});

it('keeps following when a caption is clicked as the next one commits (native run 9)', async () => {
  const scroller = await renderPanel();
  await listChanges(scroller);
  const caption = scroller.querySelector('p');
  if (!caption) throw new Error('caption missing');
  caption.dispatchEvent(
    new MouseEvent('pointerdown', { bubbles: true, clientX: 100, clientY: 200 })
  );
  // While the button is down, the committed caption's layout move lands.
  scrollHeight = 1_024;
  clockMs += 200;
  scroller.scrollTop = 1_024 - CLIENT_HEIGHT - 59;
  act(() => {
    scroller.dispatchEvent(new Event('scroll'));
  });
  window.dispatchEvent(new MouseEvent('pointerup', { bubbles: true }));

  expect(jumpPillVisible()).toBe(false);
  expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
});
