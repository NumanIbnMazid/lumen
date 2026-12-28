/**
 * Capture the README and setup guide screenshots from the real desktop interface.
 *
 * The page runs in a clean browser against the development bridge, so it never
 * opens a Lumen library, contacts a provider or records audio. Every meeting,
 * name and sentence below is invented for these pictures.
 *
 *   node tests/e2e/scripts/capture-docs-screenshots.mjs [name ...]
 *
 * Needs `cwebp` (Homebrew: `webp`) and Google Chrome, or set
 * LUMEN_SCREENSHOT_CHANNEL to another Playwright channel.
 */
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, readFileSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from '@playwright/test';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '../../..');
const OUT = join(ROOT, 'docs/images/screens');
const PORT = Number(process.env.LUMEN_SCREENSHOT_PORT ?? 1437);
const BASE_URL = `http://localhost:${PORT}`;
const VERSION = JSON.parse(readFileSync(join(ROOT, 'package.json'), 'utf8')).version;

/** Runs inside the page, before the app, and dresses the development bridge. */
function installDemo({ version, theme, settings }) {
  const DAY = 86_400_000;
  const now = Date.UTC(2026, 11, 15, 4, 30);
  const meeting = (id, title, daysAgo, minutes, lines, speakers) => ({
    id,
    title,
    status: 'done',
    createdAt: now - daysAgo * DAY,
    startedAt: now - daysAgo * DAY,
    endedAt: now - daysAgo * DAY + minutes * 60_000,
    durationMs: minutes * 60_000,
    segmentCount: lines,
    speakerCount: speakers,
    declaredLanguage: 'en',
    detectedLanguage: 'en',
  });
  const meetings = [
    meeting('mock-1', 'Garden cafe opening plan', 0, 32, 214, 4),
    meeting('mock-2', 'Website refresh check-in', 1, 24, 163, 3),
    meeting('mock-3', 'Volunteer rota for March', 2, 18, 121, 3),
    meeting('mock-4', 'Supplier call: bakery', 4, 27, 188, 2),
    meeting('mock-5', 'Book club: chapter six', 6, 51, 342, 4),
    meeting('mock-6', 'Neighbourhood festival budget', 9, 44, 297, 4),
  ];
  const people = ['Maya Torres', 'Oliver Grant', 'Priya Nair', 'Sam Whitfield'];
  const speakers = (meetingId, count) =>
    people.slice(0, count).map((name, index) => ({
      id: `${meetingId}-sp-${index + 1}`,
      meeting_id: meetingId,
      label: `S${index + 1}`,
      name,
      match_source: index % 2 ? 'auto' : 'manual',
    }));
  const script = [
    [0, "Thanks for joining. Let's settle the opening date and what still needs doing."],
    [1, 'The kitchen inspection is booked for the ninth, so the fifteenth is realistic.'],
    [2, 'That works for the menu. I can have the final version ready by Friday.'],
    [0, 'Great. Do we want a quiet first week, or announce it straight away?'],
    [3, 'A quiet week helps. We can fix small problems before the neighbours all arrive.'],
    [1, 'Agreed. I will order the outdoor tables today because delivery takes ten days.'],
    [2, 'Can we also print the allergen list? People always ask on the first visit.'],
    [3, 'I will add it to the counter display and the website.'],
    [0, 'Perfect. Quiet opening on the fifteenth, then the announcement a week later.'],
    [1, 'One question left: who is looking after the plants at the entrance?'],
    [2, 'I can do that. My sister runs a nursery and offered us a discount.'],
    [0, 'Lovely. That covers everything for today. Thank you, everyone.'],
  ];
  let clock = 2_000;
  const transcript = script.map(([who, text], index) => {
    const start = clock;
    clock += 1_400 + text.split(' ').length * 330;
    return {
      id: `line-${index + 1}`,
      meeting_id: 'mock-1',
      start_ms: start,
      end_ms: clock - 400,
      language: 'en',
      speaker_id: `mock-1-sp-${who + 1}`,
      created_at: now + start,
      text,
    };
  });
  const section = (id, title, content, start, end) => ({
    id,
    title,
    content,
    speakers: [],
    anchorTimeS: start,
    endTimeS: end,
    transcriptContext: null,
    originalContent: null,
    manuallyEditedAt: null,
  });
  const summary = {
    title: 'Garden cafe opening plan',
    createdAt: now + 1_950_000,
    sections: [
      section(
        's1',
        'Summary',
        'The group agreed a quiet opening on the 15th, with the public announcement one week later. The kitchen inspection on the 9th is the only date that could move the plan.',
        2,
        42
      ),
      section(
        's2',
        'Decisions',
        '- Open quietly on the 15th and announce a week later.\n- Print an allergen list for the counter and add it to the website.\n- Order the outdoor tables now, because delivery takes ten days.',
        14,
        48
      ),
    ],
    actionItems: [
      'Oliver: order the outdoor tables today.',
      'Priya: finish the menu by Friday and arrange the entrance plants.',
      'Sam: add the allergen list to the counter display and the website.',
    ],
    keyTimestamps: [
      { label: 'Opening date', timeS: 7 },
      { label: 'Outdoor tables', timeS: 28 },
    ],
  };
  const voices = people.map((name, index) => ({
    id: `voice-${index + 1}`,
    name,
    sessionsAttended: 6 - index,
    totalSegments: 402 - index * 87,
    totalSpeakingMs: 3_900_000 - index * 760_000,
    firstSeenAt: now - (40 - index * 6) * DAY,
    lastSeenAt: now - index * DAY,
  }));

  // The bridge's live simulator streams its own test lines. Show the script instead.
  const liveLine = new Map();
  const relabel = (row) => {
    if (!row || row.meeting_id !== 'live-sim' || typeof row.text !== 'string') return row;
    if (!liveLine.has(row.start_ms)) {
      liveLine.set(row.start_ms, liveLine.size % script.length);
    }
    const [who, text] = script[liveLine.get(row.start_ms)];
    const partial = String(row.id).startsWith('partial:');
    const spoken = row.text.split(' ').length;
    return {
      ...row,
      speaker_id: `live-sim-sp-${who + 1}`,
      text: partial ? text.split(' ').slice(0, spoken).join(' ') : text,
    };
  };

  const answers = {
    get_settings: (value) => ({ ...value, theme, ...settings }),
    get_settings_boot: (value) => ({ ...value, theme, ...settings }),
    get_diagnostic_info: () => ({
      appVersion: version,
      platform: 'macos',
      arch: 'aarch64',
      bundleIdentifier: 'app.lumen.desktop',
    }),
    get_app_update_status: () => ({ kind: 'current', includePrereleases: false, revision: 1 }),
    get_active_transcription_backend: () => 'speechmatics',
    search_meetings: () => meetings,
    search_meetings_page: (value) => ({
      ...value,
      items: meetings,
      total: meetings.length,
      unfilteredTotal: meetings.length,
      availableLanguages: ['en'],
      page: 1,
    }),
    get_meeting: (value, args) =>
      args?.id === 'live-sim'
        ? { ...value, title: 'Garden cafe opening plan', speakerCount: 4, createdAt: now }
        : (meetings.find((entry) => entry.id === args?.id) ?? meetings[0]),
    speakers_list: (_value, args) => {
      const id = args?.meetingId ?? args?.meeting_id ?? 'mock-1';
      return speakers(id, meetings.find((entry) => entry.id === id)?.speakerCount ?? 4);
    },
    get_transcript_segments: (value, args) =>
      (args?.meetingId ?? args?.meeting_id) === 'live-sim' ? value.map(relabel) : transcript,
    get_transcript_segments_since: (value) => (Array.isArray(value) ? value.map(relabel) : value),
    get_summary: (value) => ({ ...value, ...summary }),
    list_voice_library_profiles: () => voices,
    list_folders: () => [
      { id: 'folder-1', name: 'Cafe', createdAt: 0 },
      { id: 'folder-2', name: 'Community', createdAt: 0 },
    ],
    list_tags: () => [
      { id: 'tag-1', name: 'Follow up', color: null, createdAt: 0 },
      { id: 'tag-2', name: 'Decision', color: null, createdAt: 0 },
    ],
  };

  let bridge;
  Object.defineProperty(window, '__TAURI_INTERNALS__', {
    configurable: true,
    get: () => bridge,
    set: (value) => {
      const { invoke, transformCallback } = value;
      bridge = {
        ...value,
        invoke: async (command, args) => {
          const result = await invoke(command, args);
          return answers[command] ? answers[command](result, args) : result;
        },
        transformCallback: (callback, once) =>
          transformCallback(
            (event) =>
              callback(event?.payload ? { ...event, payload: relabel(event.payload) } : event),
            once
          ),
      };
    },
  });
}

const openTab = (name) => async (page) => {
  await page.getByRole('tab', { name }).first().click();
};
/** Bring a section near the top of the scrolling panel. */
const showSection = (text) => async (page) => {
  await page
    .getByText(text, { exact: true })
    .first()
    .evaluate((element) => {
      element.style.scrollMarginTop = '48px';
      element.scrollIntoView({ block: 'start' });
    });
};

/** name, route, and what to do before the picture. */
const SHOTS = [
  {
    name: 'live-captions',
    path: '/',
    height: 530,
    act: async (page) => {
      await page
        .getByRole('button', { name: /start recording/i })
        .first()
        .click();
      await page
        .getByText(/open live/i)
        .first()
        .click();
      await page.waitForTimeout(26_000);
    },
  },
  { name: 'meetings', path: '/meetings' },
  { name: 'recap', path: '/sessions/mock-1', act: openTab('Recap') },
  { name: 'transcript', path: '/sessions/mock-1', act: openTab('Transcript') },
  { name: 'ai-chat', path: '/chat' },
  { name: 'speakers', path: '/speakers' },
  {
    name: 'setup-provider',
    path: '/',
    settings: { firstRunComplete: false },
    act: async (page) => {
      await page.getByRole('button', { name: 'Continue' }).click();
    },
  },
  {
    name: 'settings-transcription',
    path: '/settings?tab=transcription',
    act: showSection('Live caption provider'),
  },
  { name: 'settings-ai', path: '/settings?tab=recap' },
  {
    name: 'settings-backup',
    path: '/settings?tab=cloudSync',
    act: showSection('Personal backup'),
  },
  {
    name: 'settings-about',
    path: '/settings?tab=about',
    act: showSection('Automatic updates'),
  },
  { name: 'recap-light', path: '/sessions/mock-1', theme: 'daybreak', act: openTab('Recap') },
];

async function waitForServer() {
  for (let attempt = 0; attempt < 120; attempt += 1) {
    const ready = await fetch(BASE_URL).then(
      (response) => response.ok,
      () => false
    );
    if (ready) return;
    await new Promise((resolve) => setTimeout(resolve, 500));
  }
  throw new Error(`The desktop preview did not start on ${BASE_URL}`);
}

const wanted = process.argv.slice(2);
const shots = wanted.length ? SHOTS.filter((shot) => wanted.includes(shot.name)) : SHOTS;
if (wanted.length && shots.length !== wanted.length) {
  throw new Error(`Unknown screenshot. Choose from: ${SHOTS.map((shot) => shot.name).join(', ')}`);
}
mkdirSync(OUT, { recursive: true });
const server = spawn(
  'pnpm',
  ['desktop:personal', 'frontend', '--port', String(PORT), '--strictPort'],
  { cwd: ROOT, stdio: 'ignore', detached: true }
);
let browser;
try {
  await waitForServer();
  browser = await chromium.launch({ channel: process.env.LUMEN_SCREENSHOT_CHANNEL ?? 'chrome' });
  const failures = [];
  await Promise.all(
    shots.map(async ({ name, path, act, height = 800, theme = 'midnight', settings = {} }) => {
      const context = await browser.newContext({
        viewport: { width: 1280, height: 800 },
        deviceScaleFactor: 2,
        locale: 'en-GB',
        timezoneId: 'UTC',
        colorScheme: theme === 'daybreak' ? 'light' : 'dark',
      });
      try {
        await context.addInitScript(installDemo, { version: VERSION, theme, settings });
        const page = await context.newPage();
        page.on('pageerror', (error) => failures.push(`${name}: ${error.message}`));
        await page.goto(`${BASE_URL}${path}`);
        await page.waitForTimeout(3_000);
        await act?.(page);
        await page.waitForTimeout(1_200);
        const png = join(OUT, `${name}.png`);
        await page.screenshot({ path: png, clip: { x: 0, y: 0, width: 1280, height } });
        execFileSync('cwebp', ['-quiet', '-q', '88', png, '-o', join(OUT, `${name}.webp`)]);
        rmSync(png);
        console.log(`captured ${name}`);
      } catch (error) {
        failures.push(`${name}: ${error.message.split('\n')[0]}`);
      } finally {
        await context.close();
      }
    })
  );
  if (failures.length) throw new Error(failures.join('\n'));
} finally {
  await browser?.close();
  try {
    process.kill(-server.pid);
  } catch {
    // The preview already stopped.
  }
}
