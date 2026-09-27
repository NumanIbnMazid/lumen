// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { TranscriptOverlay } from './TranscriptOverlay.js';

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

function renderOverlay(): HTMLDivElement {
  act(() => root.render(<TranscriptOverlay meetingId="overlay-meeting" />));
  const scroller = container.querySelector<HTMLDivElement>('.lumen-live-transcript-scroll');
  if (!scroller) throw new Error('overlay scroller missing');
  Object.defineProperties(scroller, {
    clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
    scrollHeight: { configurable: true, get: () => scrollHeight },
  });
  scroller.scrollTop = scrollHeight - CLIENT_HEIGHT;
  return scroller;
}

function scrollTo(scroller: HTMLDivElement, top: number): void {
  clockMs += 1_000;
  scroller.scrollTop = top;
  act(() => {
    scroller.dispatchEvent(new Event('scroll'));
  });
}

it('puts the view back on the newest line after a layout-caused scroll (LUM-0294)', async () => {
  const scroller = renderOverlay();
  scroller.appendChild(document.createElement('p'));
  await new Promise((resolve) => setTimeout(resolve, 0));
  scrollHeight = 1_024;
  scrollTo(scroller, 1_024 - CLIENT_HEIGHT - 106);

  expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
});

it('leaves a reader who scrolled up where they are', async () => {
  const scroller = renderOverlay();
  scroller.appendChild(document.createElement('p'));
  await new Promise((resolve) => setTimeout(resolve, 0));
  scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -120, bubbles: true }));
  scrollTo(scroller, 400);

  expect(scroller.scrollTop).toBe(400);
});

it('stops following after a short upward wheel while captions stream', async () => {
  const scroller = renderOverlay();
  scroller.scrollTop = scrollHeight - CLIENT_HEIGHT - 40;
  act(() => {
    scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -40, bubbles: true }));
  });
  scroller.appendChild(document.createElement('p'));
  await new Promise((resolve) => setTimeout(resolve, 0));
  scrollTo(scroller, scrollHeight - CLIENT_HEIGHT - 40);
  expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT - 40);

  // Well after the reader's input, another caption shifts the list: the
  // reader who left the tail stays where they are.
  const readerPosition = scroller.scrollTop;
  vi.spyOn(performance, 'now').mockImplementation(() => 10_000_000);
  scroller.appendChild(document.createElement('p'));
  await new Promise((resolve) => setTimeout(resolve, 0));
  scrollHeight += 40;
  scrollTo(scroller, readerPosition);
  expect(scroller.scrollTop).toBe(readerPosition);
});

it('brings the newest line back after a list change no caption announces', async () => {
  const scroller = renderOverlay();
  scrollHeight += 35;
  scroller.appendChild(document.createElement('p'));
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
});
