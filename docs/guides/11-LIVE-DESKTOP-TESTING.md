# Live desktop and dashboard testing runbook

This is the canonical operator guide for testing Lumen's desktop app and admin
dashboard with real controls, registered labelled audio, managed accounts, and
every implemented vendor path. Use it for repeatable acceptance testing, bug
reproduction, and handoff between operators.

The fixture catalogue and provenance boundary remain in
[`labelled-audio-fixture-registry.md`](../project/testing/labelled-audio-fixture-registry.md).
The long-running programme state and open quality work remain in the owning
tickets and
[`core-feature-hardening-handoff.md`](../project/testing/core-feature-hardening-handoff.md).
This document is the stable **how to operate the app** reference.

## Test-account credentials — read this before asking for them

**Every credential this runbook needs is already on the machine, in
`.env.replay.local` at the repository root.** It is mode 0600 and gitignored.
Nothing here requires the owner to hand over a password, and no operator or
agent should ever ask for one.

```bash
set -a && . ./.env.replay.local && set +a
export LUMEN_DEV_LIVE_TEST_USER_ID="$LUMEN_TEST_API_USER_ID"   # the API side wants the same uuid
```

It holds `LUMEN_TEST_API_TOKEN`, `LUMEN_TEST_API_USER_ID`, and
`LUMEN_TEST_API_URL`. `pnpm dev:cloud` must already be running, and it needs
`LUMEN_DEV_LIVE_TEST_USER_ID` in *its own* environment or the replay bearer
resolves to nobody.

This is stated at the top because sessions have repeatedly reported the native
lane as "blocked on credentials" after looking in `.env.local` and `.env.test`
and never trying this filename — and have then asked the owner for something
they already had. The fuller notes are in Part IV §5; the file is the same one.

**The boundary this does not move:** these are the *test account's* credentials
for the local replay stack. A real vendor key, a production account, or
anything belonging to a person is still entered by the owner and never by an
agent (see the safety boundary below).

## What counts as evidence

Always name the execution lane in the result. The lanes answer different
questions and are not interchangeable.

| Lane | What is operated | What it proves | What it does not prove |
| --- | --- | --- | --- |
| Native interactive | Debug Tauri app, real macOS permissions, real buttons, isolated file-as-mic input | Native window, IPC, recording lifecycle, persistence, post-meeting UI, managed routing | Another OS, another device, or an untested vendor/fixture |
| Browser design QA | Real React desktop UI in Vite with the dev-only Tauri bridge and synthetic live simulator | Layout, keyboard/focus, accessibility tree, responsive states, live rendering cadence | Native IPC, macOS capture, vendor quality, persistence |
| Headless native core | Real Rust streamer, ring buffer, acoustic tap, speaker engine, and real vendor endpoint under `tauri::test::mock_app()` | The production live pipeline below the Record button, including paced delivery, terminal transcript rows, and speaker output | First-row latency, pointer navigation, OS permission prompts, native WebView behavior |
| Direct protocol probe | API probe against one vendor with sample-clock audio | Vendor protocol, partial/final timing, completion, normalized WER/CER | Desktop mixer, local speaker engine, recording UI, persisted session |
| Driven native core (LUM-0286) | The real desktop binary, driven headlessly by `LUMEN_TEST_DRIVE_MS` — no clicks, no Accessibility grant | The Rust chain in the shipped binary: start → capture → stop → finalize → post-stop speaker pass | The Record button, the Pulse window, the webview post-meeting follow-up. **UI screenshots are not evidence in this lane** — the app sits on the first-run wizard and React has mounted nothing |

Never shorten “headless native core passed” to “the desktop UI passed.” Never
call a direct probe an end-to-end desktop run. A release claim needs the lanes
required by its ticket.

## Non-negotiable safety boundary

- Use only synthetic data or public, licensed, registered fixtures. Never use a
  private recording, transcript, meeting title, participant identity, or normal
  application database as test data.
- Do not bypass authentication, signed entitlements, quota checks, macOS
  permissions, vendor routing, TLS checks, or release-build guards. The replay
  account is a supported debug seam that still exercises normal entitlement,
  routing, quota, provisioning, and usage paths.
- Do not paste passwords, access tokens, vendor keys, user UUIDs, or `.env`
  contents into a command, screenshot, issue, report, or this document.
- Do not kill or reconfigure a process you did not start. Inspect and reuse a
  healthy owner process. If isolation requires a second instance and the ports
  or data roots cannot be separated, stop and record the blocker.
- Use a fresh disposable desktop data root for every scored native replay.
  Replay mode intentionally disables library sync so test voices cannot enter a
  human library and human voices cannot contaminate the benchmark.
- Restore a dashboard routing policy only when the current test authorizes that
  reversible write. Record the original policy version and exact route before
  editing; read the restored policy back afterward.
- Grant macOS permissions through the normal system dialog or System Settings.
  A denied or unavailable permission is a test result, not something to evade.

---

## Part I — Computer-use skills and navigation discipline

### 1. Observe before acting

At the start of every run:

1. Read the current branch and working-tree state. Do not reset, stash, stage,
   or clean files that may belong to another operator.
2. Inspect existing terminals and listeners. Identify which process owns the
   API, dashboard, desktop, and Vite ports. Reuse a healthy process when its
   branch, configuration, and data boundary match the run.
3. Write down the immutable build commit, date/time, macOS version, machine
   architecture, app lane, fixture ID/checksum, route, and expected result.
4. Take a baseline screenshot only when it contains no credential, user ID,
   private meeting content, or owner-specific filesystem path.
5. Before each click, state the expected visible state change. After the click,
   verify that change. A pointer movement or successful automation call is not
   proof that the intended control acted.

### 2. Control the real Mac deliberately

Use semantic controls first and coordinates last:

- Bring the intended app to the foreground and verify its title/content before
  typing. Do not assume the most recently opened window still has focus.
- Prefer visible labels, accessibility names, keyboard focus, and stable roles
  (`button`, `tab`, `checkbox`, `dialog`) over screen coordinates.
- If a coordinate click is unavoidable, take a fresh observation immediately
  before it. Window movement, scaling, permission sheets, and the Pulse window
  can all invalidate old coordinates.
- Use one browser tab for the authoritative dashboard state and, only for a
  deliberate conflict test, a second tab for a stale draft. Label the tabs in
  the test notes so they are never confused.
- When a native permission sheet appears, stop other input, read the app name
  and requested capability, then choose the authorized action. Do not blindly
  press Return.
- After opening a menu, modal, drawer, or popover, confirm focus moved inside
  it. Close with its visible control or `Escape`, then confirm focus returns to
  the trigger.
- Wait on an observable state (`Recording`, `Paused`, `Stopping…`, saved policy
  version, completed recap), not an arbitrary sleep. Record timeout boundaries.

### 3. Multi-monitor, occlusion, focus, and concurrent-use protocol

A window being open does not mean it is visible, on the expected display, or
receiving input. macOS keyboard focus is shared across displays and Spaces; a
second monitor does not isolate automation from a person using the computer.
Treat foreground ownership as a precondition for every destructive or typed
action.

#### Establish the window map

Before starting the recording matrix:

1. Record the number of connected displays, their scaling, which display owns
   the menu bar, the active Space, and whether Stage Manager or a full-screen
   app is in use. Do not include private desktop contents in evidence.
2. Locate and distinguish the Lumen main window, Pulse window, dashboard
   browser window, relevant terminal, and any macOS permission sheet by app,
   window title, visible content, and current state. “A dark Lumen window” is
   not a sufficient identity check.
3. Assign a stable role to each display in the observation notes—for example,
   main app and Pulse on display A, dashboard on display B. The assignment is a
   test convention, not an assumption about where a window remains.
4. Check for minimized, full-screen, tiled, hidden, off-screen, and occluded
   windows. Use `Command+Tab` to activate an application and `Command+\`` to
   cycle its windows; use the Window menu or Mission Control to identify a
   window before moving it. Do not drag an unidentified window by remembered
   coordinates.
5. If a display was disconnected, re-scaled, mirrored, or rearranged, discard
   every saved coordinate and screenshot-derived target. Re-observe all
   windows and verify that critical controls remain on-screen.

#### Focus guard before every action

Immediately before clicking, typing, pasting, pressing a shortcut, or
confirming a dialog, verify all of these:

- the intended application is frontmost;
- the intended window—not another window from the same app—is key;
- its title/content and the expected control state match the observation;
- no permission sheet, alert, menu, popover, or browser autofill surface is
  intercepting input;
- the pointer target or keyboard focus indicator is visible;
- no person or other automation has interacted with the Mac since the last
  observation.

After the action, verify the expected state change in the same window. If the
window, focus, display arrangement, or UI state changed between observation
and action, treat the action as **not executed** and reacquire state. Never
repeat a click blindly: a repeated click can turn Start into Stop, unmute a
microphone, submit a second bonus grant, or overwrite a routing draft.

Typed input has the strictest guard. If focus cannot be proven, do not type.
Clear non-secret test fields before retrying so partial input cannot be
mistaken for the intended value. Never use clipboard history as evidence that
text reached the correct field.

#### When another person is using the Mac

Visible native UI automation and simultaneous human use are not safely
composable in one macOS login session. Keyboard focus and pointer ownership are
global even when windows are on different monitors.

- At the first human pointer, keyboard, Space, or application switch, stop
  issuing UI input. Preserve the last confirmed state and timestamp the
  interruption.
- Continue only background-safe observation or non-interactive commands that
  cannot alter the owner's processes or files.
- Resume native UI input only after a quiet boundary, then rediscover displays,
  Spaces, frontmost app, key window, dialogs, and recording state from scratch.
- Do not pull a window to the foreground while the person is typing. Do not
  “win” focus back in a loop.
- For genuinely concurrent work, use a dedicated physical test Mac, a separate
  interactive login/VM with its own display session, or schedule an exclusive
  UI-test interval. A different Space or monitor alone is not isolation.

An interruption does not automatically invalidate audio already captured.
Mark the interval, then verify timestamp continuity, transcript continuity,
provider connection, microphone/system-audio state, and whether the app stayed
Recording while backgrounded. Exclude latency samples whose observation point
was hidden or interrupted.

#### Required focus and display edge-case matrix

Run these independently; do not combine them into one ambiguous session:

| Case | Action | Required observation |
| --- | --- | --- |
| Pulse on another display | Put Pulse on display B and main Lumen on A | Captions/status remain current; controls act only in the targeted window |
| Window fully occluded | Cover Lumen with another non-private test window, then reveal it | Recording and transcript continue; reveal does not reset or jump state |
| App backgrounded | Activate the dashboard or terminal for a bounded interval | Native capture continues; provider/elapsed/transcript recover without duplication |
| Minimize and restore | Minimize the noncritical window, then restore semantically | No stale screenshot target is reused; state is unchanged except elapsed time |
| Space/full-screen switch | Move away from and return to the Lumen Space | Recording lifecycle continues and focus is explicitly reacquired |
| Same-app window ambiguity | Open main and Pulse, then cycle windows | Title/content check prevents a main-window shortcut from acting in Pulse or vice versa |
| Focus stolen before typing | Deliberately activate another safe field between observation and input | Guard aborts; no text or shortcut is sent to the wrong app |
| Permission sheet during start | Trigger an authorized first-use prompt | Input stops, sheet/app/capability are read, and recording state is re-read afterward |
| Display scale/arrangement change | Change scaling or rearrange displays before a non-recording UI pass | Coordinates are discarded; controls remain visible and usable after rediscovery |
| Display disconnect/reconnect | Exercise only outside a valuable recording | Windows recover on an available display; no off-screen modal blocks the next run |
| Human-use interruption | Simulate one pointer or app-switch intervention | Automation yields, journals the interval, and performs full focus/state reacquisition |

For browser design QA, also record `document.visibilityState`. Hidden browser
tabs may throttle timers, and the Lumen simulator can deliberately skip work
while hidden. A hidden-tab timing result is not native-background evidence and
must not be reported as caption latency.

#### 3a. No-focus mechanics for the background lane

The background replay variant (Part III §1) is driven without any synthetic
pointer or keyboard event, so the "typed into the wrong window" class is
structurally impossible rather than guarded:

- **Input** is accessibility-action only:
  `swift scripts/agents/native-lane/ax-press.swift <pid> press "<label>"`
  resolves the button from the target pid's own accessibility tree and
  performs `AXPress` — no coordinates, no focus, no z-order dependence. Always
  run the read-only `swift …/ax-press.swift <pid> dump` first; WKWebView
  exposes its tree lazily and the script wakes it (`AXManualAccessibility`).
  If the dump shows no `AXWebArea` after the wake-up, stop — do not fall back
  to coordinate clicks. The scripts run via `swift <file>`; they are not
  executables.
- **Windows still order to the front, without taking focus.** `show()` orders
  the Pulse (and overlay) window above the operator's windows even from an
  inactive app — it will not take a keystroke, but it can cover what they are
  reading. Corner placement mitigates; say so in the evidence when it matters.
- **The main window's "Open Recording Window" affordance lies in this lane.**
  It appears when Pulse is not focused — and in background mode Pulse is never
  focused, so the affordance shows while Pulse is open and recording. Do not
  file that as a defect from this lane.
- **Observation** is window-id only: enumerate with
  `swift scripts/agents/native-lane/winlist.swift <pid>`, capture with
  `scripts/agents/native-lane/shot-window.sh <wid> <out.png>`. Never a
  whole-screen capture on a machine somebody is working on.
- **Pixels are advisory in this lane.** An occluded or fully hidden WebView may
  stop painting while audio capture and database writes continue, so a stale
  screenshot is not evidence of a stall. The disposable root's database and the
  launch terminal's log stream are the ground truth; never report
  pixel-derived latency from an occluded window.
- Both permissions (Accessibility for the automation host, Screen Recording
  for `screencapture`) must already be granted; preflight them and never let a
  scored run trigger a permission prompt.

### 4. Keyboard and accessibility pass

Run the main workflow once without a pointer:

1. Use `Tab` and `Shift+Tab` from the top of the window. Every actionable
   control must be reachable in a logical order and display a visible focus
   indicator.
2. Activate buttons with `Space` or `Return`; change native selects with arrow
   keys; close dismissible dialogs and popovers with `Escape`.
3. In the dashboard routing editor, verify the primary-vendor controls are
   announced distinctly: Batch transcription, Live transcription, Recap, and
   Chat.
4. In a session, open **Recap**, **Transcript**, **Notes**, **Audio Playback**,
   and **Video Playback** as tabs. Verify the selected tab exposes
   `aria-selected=true` and focus is not lost when the content changes.
5. Open a transcript speaker name. The picker must focus its search input,
   expose menu items, close on `Escape`, and restore focus to the same speaker
   control.
6. With VoiceOver enabled, listen to one caption row, one meeting row, capture
   status transitions, a speaker-correction success, a recap error, and an
   Assistant abstention. Fields must not run together and dynamic status must
   not announce every partial word. Known limit (LUM-0294, follow-up LUM-0297):
   while somebody is speaking, a VoiceOver scroll through the live captions is
   put back on the newest line, because it arrives with no input event the
   pane can tell from a layout move. Scroll with the keyboard or trackpad while
   VoiceOver is on, or read the saved transcript.
7. Check 200% browser zoom and a narrow window. Test daybreak plus one dark
   theme. Include hover, focus, disabled, loading, empty, success, warning, and
   error states.

Accessibility acceptance uses WCAG 2.2 AA principles: semantic controls,
visible focus, meaningful names, focus containment/restoration, text error
messages, and at least 24×24 CSS-pixel web targets. Record the exact exception
when native sizing follows a platform convention instead.

### 5. macOS permissions

#### Microphone

The first native recording may request microphone access. Approve it only for
the intended Lumen debug or packaged app. If it was previously denied:

1. Open **Apple menu → System Settings → Privacy & Security → Microphone**.
2. Enable the intended Lumen app/build.
3. Quit and relaunch that app if macOS or the app requests it.
4. Start a short isolated recording and verify the Pulse signal track responds
   to the selected microphone.

Apple documents the current path in
[Allow use of the microphone and audio input](https://support.apple.com/guide/mac-help/mchl7fa8e3cc/mac).

#### System audio

Lumen uses ScreenCaptureKit on macOS 12.3+ for system audio. The app checks
permission before capture and returns an actionable error rather than silently
falling back to mic-only.

1. Turn on **Capture system audio** in Lumen.
2. If prompted, choose **Allow** or **Allow While Using the App** for the
   intended Lumen build.
3. If no prompt appears or access was denied, open **Apple menu → System
   Settings → Privacy & Security → Screen & System Audio Recording** and enable
   Lumen.
4. Quit and relaunch Lumen; newly granted ScreenCaptureKit access can require a
   restart.
5. Play a registered fixture or synthetic tone through the selected system
   output and verify the capture status/signal changes with the microphone
   muted.

Apple documents the current path in
[Allow apps to use screen and audio recording](https://support.apple.com/guide/mac-help/mchl592e5686/mac).

For deterministic file-as-mic replay, keep **Capture system audio** off. That
avoids recording ambient computer sound and prevents double-feeding the
fixture.

#### Accessibility permission for automation

The Lumen product does not require Accessibility permission for recording. A
computer-control tool may require it to operate the Mac. Grant it only to the
specific approved automation host under **System Settings → Privacy & Security
→ Accessibility**, never to an unknown binary, and remove it when the testing
need ends. Apple documents this control in
[Allow accessibility apps to access your Mac](https://support.apple.com/guide/mac-help/mh43185/mac).

### 6. Browser/dashboard operating method

- Use the URL printed by `pnpm dev:cloud`; the defaults are API
  `http://127.0.0.1:8787` and dashboard `http://127.0.0.1:1440`, but process
  output is authoritative.
- Use the ordinary browser window for manual testing. For automated observation,
  locate controls by role/name and re-read the DOM after each state change.
- Capture browser console errors, page errors, failed network requests, HTTP
  status, and the response's stable error code. Never record authorization
  headers or complete response bodies that may contain identifiers.
- When an accessibility-tree summary looks truncated or suspicious, inspect
  the DOM/computed accessible name before filing a defect. A prior run almost
  filed a dangling-label bug that was only tool-output truncation.
- For a concurrency test, open the routing page in two independent tabs. Load
  both at the same version, save tab A, then attempt tab B. Tab B must preserve
  its stale draft, show a conflict, and offer **Reapply draft** or **Reload
  current—discard draft**. Never use this pattern against production.

### 7. Observation journal

Keep one row per meaningful transition:

| Time from start | Action/input | Expected | Visible result | Native/log result | Verdict |
| --- | --- | --- | --- | --- | --- |
| 00:00 | Start recording | Pulse opens, route shown | Recording, timer running | session open | Pass/fail |
| 00:01 | First audio tick | Heard-audio status | signal moves | audio accepted | Pass/fail |
| 00:02 | First partial | readable live tail | text appears | partial event | latency |
| 00:05 | First final | stable row | row stops rewriting | final persisted | latency |
| end | Stop recording | bounded finalize | Stopping… then session | close/completion | Pass/fail |

Do not infer a backend event solely from animation. Pair visible evidence with
the narrowest safe log, API, or persisted readback available.

---

## Part II — Lumen environment, accounts, credits, dashboard, and vendors

### 1. Preflight

From the repository root:

```bash
git status --short --branch
pnpm --version
rustc --version
```

Then:

1. Confirm the intended branch and commit.
2. Confirm registered fixtures exist and match their committed or registry
   checksum.
3. Confirm vendor credentials are present only in an approved ignored secret
   environment. Do not print them.
4. Confirm whether the cloud stack will use in-memory storage or PostgreSQL.
   The dashboard must state **Temporary in-memory store** or **PostgreSQL
   store**; authentication identity is a separate fact.
5. Confirm no normal Lumen desktop instance is using the test data root.

### 2. Start or reuse the cloud stack

```bash
pnpm dev:cloud
```

The script:

- creates/reuses local signing keys under the ignored `.dev/cloud/` directory;
- writes the local API URL and entitlement public key to the desktop's ignored
  environment;
- configures the dashboard's local admin session;
- starts the API, dashboard, and landing app;
- forwards real server-side vendor keys without writing them to desktop or
  dashboard environment files;
- defaults to an in-memory control-plane store unless
  `LUMEN_DEV_USE_POSTGRES=1` is explicitly configured.

Do not start a duplicate if an owner process already provides the correct
stack. Do not press `Ctrl+C` in a terminal you did not start.

### 3. Dashboard authentication modes

There are two supported modes:

- **Local dev-token mode:** `pnpm dev:cloud` configures the synthetic local
  admin token used by the dashboard. The browser enters the dashboard without
  a password. An explicit dev token plus a loopback API keeps this mode active
  even when Supabase is also configured. This token is for local development
  only and is not a production login bypass.
- **Supabase mode:** on a non-loopback/deployed dashboard without the explicit
  local dev-token condition, use the normal dashboard sign-in/MFA flow. The
  account must carry the admin role. Do not change role claims merely to
  unblock a test.

The local API also defines synthetic non-admin principals for memory-backed
unit/development paths. Do not use the non-UUID `pro_user` or `free_user`
principals for PostgreSQL native replay: PostgreSQL/Supabase foreign keys
require a real, existing UUID-backed test user.

### 4. Set up the test account

Use a dedicated, non-production Supabase account created through the normal
product sign-in flow.

1. In the desktop first-run flow or **Settings → Storage & backup**, sign in with
   the test account. Keep its email and UUID out of reports.
2. If eligible, use **Claim trial & refresh plan** (or **Sign in, claim trial &
   refresh plan**) in the first-run flow. Trial claims still enforce one claim
   per account and device fingerprint.
3. If the trial is already claimed, the device was already used, or the account
   has a subscription, do not reset the fingerprint or alter the database.
   Use the existing test subscription or an audited admin bonus grant.
4. In **Settings → Storage & backup**, use **Refresh plan** and confirm the displayed
   plan, included minutes/credits, and managed/BYOK state.
5. In dashboard **Users**, find the same test account and verify account status,
   subscription/trial, active sessions, usage, and effective managed config.

For guarded native replay, the API must map its dedicated local replay bearer
to this existing UUID-backed user:

- server process: `LUMEN_DEV_LIVE_TEST_USER_ID=<test-user-uuid>`;
- debug desktop: `LUMEN_TEST_API_USER_ID=<same-test-user-uuid>` and
  `LUMEN_TEST_API_TOKEN=tok-live-test` (the repository's fixed, non-secret,
  non-production replay bearer);
- both sides use the API URL printed by `pnpm dev:cloud`.

Keep these values in an ignored, mode-0600 local environment file or an
approved secret store. Source that file into the API and desktop terminals;
do not paste the values into shell commands. The replay token is accepted only
in non-production and only when the server mapping is a syntactically valid
existing UUID. Normal signed entitlement, route, quota, provisioning, and
usage enforcement still run.

### 4b. Check and top up the test account without the dashboard

The dashboard is the supported surface, and §5 below is its procedure. But the
same two actions are one `curl` each against the admin API, which is what an
automated lane can use — and being able to check the allowance before a run is
worth more than being able to grant one after it fails.

The dev admin bearer is `tok-admin` (override with `LUMEN_DEV_ADMIN_TOKEN`). It
is a local non-production token, exactly like `tok-live-test`.

**Read the account's current allowance:**

```bash
set -a && . ./.env.replay.local && set +a
curl -s -H "Authorization: Bearer ${LUMEN_DEV_ADMIN_TOKEN:-tok-admin}" \
  "$LUMEN_TEST_API_URL/admin/users?limit=200" |
  python3 -c "import json,sys,os
u=os.environ['LUMEN_TEST_API_USER_ID']
r=[x for x in json.load(sys.stdin)['users'] if x['userId']==u][0]
print('status', r['status'], '| plan', r['plan']['planSlug'],
      '| included', r['plan']['includedMinutes'],
      '| bonus', r['usageAdjustments']['bonusMinutes'],
      '| used', r['usage']['minutesUsed'])"
```

**Grant bonus minutes and credits** (audited as `user.usage_adjustment`; the
direction is `bonus`, *not* `grant`):

```bash
curl -s -X POST \
  -H "Authorization: Bearer ${LUMEN_DEV_ADMIN_TOKEN:-tok-admin}" \
  -H "Content-Type: application/json" \
  -d '{"direction":"bonus","minutes":600,"aiCredits":600}' \
  "$LUMEN_TEST_API_URL/admin/users/$LUMEN_TEST_API_USER_ID/usage-adjustment"
```

**Confirm the desktop will accept it** — this is the check that actually
matters, because it exercises the signature the app verifies:

```bash
curl -s -H "Authorization: Bearer $LUMEN_TEST_API_TOKEN" \
  "$LUMEN_TEST_API_URL/me/entitlements" |
  python3 -c "import json,sys;d=json.load(sys.stdin)['payload']
print(d['status'], d['minutesRemaining'], 'minutes remaining')"
```

**What a bonus cannot do.** It adds allowance; it does not activate a
no-plan or suspended account, and it does not extend a subscription period.
There is **no admin route to extend a period** — the writable user routes are
`status`, `byok`, `usage-adjustment` and the config overrides. If the account
needs a period rather than minutes, that is a dashboard/Paddle action, not one
this lane can take.

### 5. Grant bonus minutes or AI credits

Bonus usage is the supported way to increase a test account's allowance. It is
audited; it does not erase recorded usage or activate a suspended/no-plan
account.

1. Open dashboard **Users** (`/users`).
2. Search for and select the dedicated test account. Verify the drawer belongs
   to the intended account before changing anything.
3. In the drawer footer, select **Grant bonus**.
4. Keep **Adjustment type → Grant bonus allowance**.
5. Enter whole-number **Minutes** and/or **AI credits**. At least one must be
   greater than zero. Each adjustment allows at most 10,000 minutes and 10,000
   credits.
6. Select **Grant bonus**. Wait for the modal to close and the usage section to
   show **Includes admin bonus** with the new totals.
7. Select **Refresh usage** and verify the same totals remain.
8. In the desktop, refresh the plan and verify included allowance increased.
9. Open dashboard **Audit log** and confirm a `user.usage_adjustment` entry for
   the intended test account without copying its identifier into evidence.

Use **Reduce usage** only to correct synthetic recorded usage for the current
billing period. It cannot reduce below zero and is not a general reset. Do not
delete usage rows directly.

If the test account is suspended, has no usable trial/subscription, lacks the
needed managed capability, or cannot be found, bonus allowance is not a bypass.
Repair the supported account state or record the run as blocked.

### 6. Enable managed or BYOK mode

In dashboard **Users**, the selected account drawer shows **Vendor access**.
Use **Enable own-key mode** only for a BYOK test leg; use **Disable own-key
mode** to return to managed routing. Refresh the desktop plan after changing
the flag.

- **Managed:** the dashboard policy selects the vendor; master keys stay on the
  API; the Pulse window shows the active backend.
- **BYOK/direct:** enable own-key mode, then use **Desktop → Settings →
  Transcription** to enter the key in its password field. Never paste a key into
  a command or screenshot.
- A managed run does not prove BYOK, and a direct run does not prove the relay.
  Record `managed-direct`, `managed-relay`, or `BYOK-direct` exactly.

### 7. Change the managed vendor safely

Implemented realtime adapters are **Speechmatics**, **Soniox**, **ElevenLabs**,
**AssemblyAI**, and **Meta Muse**. AssemblyAI and Muse use the managed relay.
Their presence in the registry is not evidence that their quality matrix passed.

1. Open dashboard **Vendor routing** (`/vendor-routing`).
2. Record the visible policy version and the current Live transcription
   primary/fallback chain. Do not copy private operator identifiers.
3. In **Vendor registry**, confirm the target is active and advertises
   `stt.live`.
4. Select **Edit routing**.
5. Change **Primary vendor for Live transcription**. If selecting the existing
   fallback, confirm the former primary moves into that fallback position.
6. Confirm primary and fallbacks are distinct. Do not leave a phantom fallback
   that names the primary again.
7. Select **Preview changes**. Read every operational change and pricing side
   effect. Save must remain disabled until the current draft has a successful
   preview.
8. Select **Save**. Wait for the saved version announcement.
9. Reload the page and verify the new version and exact chain. Treat this
   readback—not the click—as the persisted result.
10. Start a **new** desktop recording. Confirm the provider label in Pulse;
    never assume an in-progress session switched vendors.
11. After the leg, repeat the edit/preview/save/reload sequence to restore the
    authorized original policy, then read the exact original chain back.

If the stored policy is invalid, the page must say **Stored policy is invalid
and inactive** and all runtime routing must fail closed until an administrator
uses **Review safe repair**, previews, and explicitly saves a valid
replacement. Never hide or hand-edit around this state.

### 7b. Add a missing live speech rate

Missing realtime pricing leaves usage pending with `usage_rate_card_missing`;
no zero-cost substitute is applied. Use the administrator flow only with a
verified provider price, or an explicitly synthetic rate in an isolated
in-memory test store.

1. Open **Rate cards** (`/rate-cards`), then **Add live speech rate**.
2. Select **Speech provider** and **Live SKU** (Realtime standard or Realtime
   enhanced). Verify which SKU the affected plan actually uses.
3. Enter **USD per audio hour** and **Pricing source or invoice reference**.
   Convert the unit deliberately against the source; leave private invoice
   details, credentials and account identifiers out of the reference.
4. Select **I verified this rate and its per-hour unit against the source.**
   **Create rate card** stays disabled until the required fields are valid.
5. Select **Create rate card** once. The form disables while saving. A duplicate
   provider/SKU shows an error and preserves the existing rate. A storage or
   audit failure must leave no newly active rate and allow a later retry.
6. After success, inspect the new card's provider, SKU, hourly cost and source;
   reload the page and verify the same values. Confirm `rate_card.create` in
   **Audit log**. Creating a card must never overwrite another provider's rate.
7. Allow the native usage queue to retry; verify the formerly pending batch is
   accepted exactly once. A successful form submission alone does not prove
   outbox recovery. Do not restart an API serving somebody's active recording
   merely to accelerate this check.

Check keyboard focus, invalid/blank input, saving, duplicate and failure states.
Prices are operator-entered data; the provider's presence in the selector does
not establish its price or successful live acceptance.

### 8. Dashboard areas used during a run

| Area | Purpose |
| --- | --- |
| Overview | Confirm control-plane availability and storage backend |
| Users | Account status, plan/trial, usage, bonus grant, BYOK permission, effective config |
| Vendor routing | Select and read back managed capability routes |
| Vendor ops | Vendor lifecycle/usage health and operational status |
| API logs | Filter provider/operation status without exposing headers or payload secrets |
| Audit log | Confirm routing, usage, account, and config operator actions |
| Managed config / Config rollouts | Inspect global/per-user effective settings; do not alter unless in test scope |
| Rate cards / Finance | Confirm cost attribution when the test explicitly includes billing |

---

## Part III — App-specific desktop procedure

### 1. Start the desktop

For a normal native debug run:

```bash
pnpm --filter @lumen/desktop dev
```

The equivalent package command starts Vite and `tauri dev`. Use only one
instance on the normal data root. If a build is already running, identify its
branch, environment, and data root before reuse.

For a deterministic native replay, first create a new disposable directory and
load the guarded replay environment without placing secrets in shell history:

```bash
replay_data_root=$(mktemp -d /tmp/lumen-live-replay.XXXXXX)
export LUMEN_TEST_REPLAY=1
export LUMEN_TEST_DATA_DIR="$replay_data_root"
export LUMEN_TEST_API_URL="<API URL printed by dev:cloud>"
export LUMEN_TEST_AUDIO_FILE="$PWD/fixtures/audio/librispeech/1089.wav"
pnpm --filter @lumen/desktop dev
```

`LUMEN_TEST_API_TOKEN` and `LUMEN_TEST_API_USER_ID` must already be present in
the shell from the approved local secret environment. Do not inline them in the
command. Replay activation requires a debug build, `LUMEN_TEST_REPLAY=1`, the
complete account tuple, a fresh data root, and a WAV path. It cannot compile
into a release build.

#### Checking independent transcription and speaker diarization (LUM-0288–0290)

The admin control is **Speaker diarization** on Managed config, plan technical
profiles and per-user overrides. **Local acoustic engine** and **Speech provider**
share saved voice profiles and confirmed names. Select the live transcription
service independently under Vendors. These settings apply to new recordings.
Use a test-account override for comparisons; never change production routing
for an evaluation.

For each supported provider, run separate local and provider-mode recordings
from the same registered fixture, with a fresh disposable data root for each
scored run. Use the registered separate enrollment samples when checking profile
continuity. Compare saved profile ids, confirmed names, unknown-speaker errors,
text coverage, stop/drain behavior and speaker corrections after reconnects.
Changing a connection’s temporary label must not rename a person.

AssemblyAI and Meta Muse use the managed server relay; their permanent API keys
stay on the server. Configure keys in the ignored local environment, never in
desktop settings or ticket evidence. AssemblyAI does not support live Bengali.
Muse supplies approximate turn clocks rather than word timestamps; mixed or
partly labelled turns must retain uncertainty instead of inventing word timing
or a person’s name. Record the provider, identity mode and verification lane in
every result. Missing credentials or native permissions are explicit untested
conditions, never a pass.

#### Live speaker names come from each turn's own audio (LUM-0287)

When speaker diarization is set to **Local acoustic engine** (the default),
live speaker names are decided by the live row attributor, not the older
4-second grid. Each transcript turn is judged from its own audio and everyone
heard so far is re-grouped about once a second. What an operator should see:

- `[lumen] live row attribution starting` in the log when recording starts,
  then `[live-rows] live row attribution active` once the attributor has loaded
  the speaker model on its own thread (normally well under a second; on a first
  run it waits for the model download). Until that second line, and for the
  whole session if it never appears, the older grid writers name the rows.
  `[live-rows] attributor stopped unexpectedly` means the attributor died and
  the grid took over again for the rest of the meeting.
- The in-progress caption at the bottom carries no speaker of its own. Words
  that continue the turn on screen join that turn and show its speaker. A
  caption the turn tracker treats as a new turn has no name until its line is
  committed and the attributor has heard about 1.5 s of it (at most 4 s) — so a
  new person's first line may read `Unknown speaker` briefly.
- Lines still waiting for a speaker sit together under **one** `Unknown
  speaker` heading with one time range, in all three live panes (LUM-0294).
  No chip row (`Unknown speaker · 00:04`) repeats a heading: chips appear only
  on a line that holds more than one speaker. A line with a speaker, a line the
  engine withdrew, and a line a reader marked as nobody each keep their own
  heading. The heading of such a group is a plain label, with no "change
  speaker for all N lines": nothing says one person spoke them, so each line is
  corrected on its own — lines joined into one printed row through **Correct a
  part**, which lists each of them. When the names arrive the waiting lines
  move under their speakers. If nobody is named at all (for example with the
  speaker engine off), the whole live session reads as one `Unknown speaker`
  group; that is expected. The grouping is live only; the no-repeated-chip rule
  applies to saved transcripts too. A reply of one or two words that nobody was found
  for ("Yes.", "Thank you.") sits in one quiet row, muted, with a small **?**
  marker, instead of under its own `Unknown speaker` heading (LUM-0307). It
  keeps its own row, set apart only by the **?** and the muted text, so check
  it does not read as the line above it; a speaker who talks again right after
  it has their name printed again, on the newest live line too. While the reply
  is still waiting for a speaker it is not yet a quiet row, so that name appears
  as the reply settles. Screen readers still hear `Unknown speaker`,
  and the line's own change-speaker button still fixes it. A longer unnamed
  line keeps its heading. In live captions a reply first joins the waiting
  `Unknown speaker` block and collapses to its quiet row, moving the lines
  below up, once the engine stops waiting for it (about 3 s) — expected. Known limit: the turn tracker can start a
  new turn inside one person's speech (LUM-0292).
- A speaker the engine gives a line shows on screen within about half a second
  of the engine deciding it — measured in the real app with nobody enrolled,
  under the earlier three-pass rule, a median of 4 s after the line appears and
  8 s for the slowest tenth, most of it
  the deliberate wait described below. Check this in the recording window, not
  only the main window: the recording window is built hidden, and its live poll
  (every 400 ms) must start once it is shown. The poll reads from 2 s below its
  newest cursor, so a name stamped just before a newer line is not skipped. Names
  that appear in bursts, many lines at once long after they were spoken, are the
  LUM-0295 defect returning (names used to wait for an unrelated relabel to force
  a full refresh — 25 s at the start of a meeting). A new speaker's `Speaker N`
  label appears once the attributor has given them lines holding enough
  speech: 2 s early in a meeting, rising as the meeting goes on to 3% of all
  line time so far, never more than 20 s (LUM-0318; before it, 2 s all meeting
  long, LUM-0299). For example, after about 7 minutes of talk a newcomer needs
  about 12 s before their number appears, and after about 11 minutes, 20 s;
  until then their lines read `Unknown speaker` with a letter tag. This is what
  keeps the short fragments a long meeting collects from showing as extra
  "Speaker 5", "Speaker 6". Someone who has only said something short ("yeah",
  "right") waits until they reach the bar, and speakers the older grid engine
  named before the attributor took over keep the older, slower rule. Measured in the
  real binary before the 2 s floor was added (driven lane, synthetic five-voice
  fixture, whose turns are all longer than 2 s; the speaker list read by a
  temporary diagnostic at every pass rather than on screen): a median of 4.4 s
  from a speaker's first line to their label (2.6–8.7 s, four speakers, one
  run), against a median of 8.8 s (up to 10.1 s) without the change, read
  whenever the app computed the list — so the comparison is indicative. The
  screen adds the recording window's 0.4 s poll. A speaker holding more than
  the bar still reading `Unknown speaker` well past the two-pass wait below is
  LUM-0299 or LUM-0318 returning. Record the time to the first name in the
  evidence.
- While a meeting runs, a `Speaker N` that nobody has named or corrected,
  that holds less than the bar as it now stands, and that has had no line for
  two minutes is taken off the speaker list (LUM-0329). Its lines read
  `Unknown speaker` until it speaks again; its next line puts it back at
  once, with the number and the colour it had. The other speakers keep their
  numbers, so the list can read `Speaker 1`, `Speaker 2`, `Speaker 4` for a
  while. Before this, every fragment numbered in a meeting's first minutes,
  when the bar is only a few seconds, stayed on the list until Stop, and a
  meeting of four showed nine or more speakers. A speaker that holds the bar
  is never taken off, however long they are silent, nor one the voice library
  named or one a reader corrected. The clock for the two minutes is the
  meeting's lines: with nobody speaking, nothing changes, and after a pause of
  two minutes or more (Pause counts) the first line from anybody takes every
  small speaker off at once, also one who spoke just before the pause. The
  list follows within about ten seconds of a rest beginning. A person who says
  a second every few minutes is taken off and put back each time; note how
  often that happens. Places are held only under the cap on listed speakers
  (20 unless the reader lowered it): over it, a small speaker that comes back
  can lose its place. A defect is any of these: another speaker's number or
  colour changing when one leaves or comes back, a returning speaker getting a
  new number while the list is under the cap, a speaker over the bar leaving
  the list, or a chip still on the list more than about ten seconds after its
  lines began to read `Unknown speaker`.
- A line shows its first speaker only after two passes in a row agree on it
  (about a second; at Stop, at once), so a new person's opening words wait
  as `Unknown speaker` rather than appear under the voice they sound most like
  (LUM-0296). A shown speaker changes only when three passes in a row agree (six
  once the line is 15 s old), going back to a speaker the line already showed
  takes six, and a speaker is taken away only after five passes in a row find
  nobody with the line's audio in hand; a line that lost its speaker gets one
  back like a first show. A line whose proposed speaker keeps changing stays
  `Unknown speaker` until two passes agree, or until Stop — that is the rule
  working, not LUM-0295 or LUM-0299. Names should not flip or blink; a line
  that swings between two speakers is LUM-0296 returning. A name the engine
  corrects carries the small auto-corrected mark.
- One enrolled person appears once in the speaker list, even when their voice
  sounds different at times (for example over a poor connection).
- With a voice library, an enrolled person keeps their name on their own lines
  when a short fragment that also sounds like them is heard at the same moment
  (LUM-0319): the group holding at least ten times the other's speech, and
  fitting the person at least as well, keeps the name. Two groups of similar
  size heard at once that both sound like the person still both read without
  the name, and so do both when the short fragment fits the person better;
  that is the rule working.
- Somebody who talks a lot should show as one speaker while the meeting runs
  and end up as one speaker in the saved transcript (LUM-0320, LUM-0322). The
  speaker-change model sometimes hears one person as two people inside a few
  seconds. Once it has also heard that person's lines as one speaker at least
  ten times, and more often than as two, the live view joins them; until then a
  long talker can show as two speakers for a while. At Stop any such majority
  joins them, so some of one speaker's lines changing at once at Stop is still
  expected. A long talker still saved as two speakers that each hold minutes of
  their speech is worth recording in the evidence, with the saved speakers'
  held times.
- Somebody who stays quiet for a long stretch comes back under the same
  speaker, not as a new "Speaker N" (LUM-0330). While a meeting fits one pass
  (about 700 turns, about 24 minutes; fewer with a large voice library or on a
  machine where passes run slow), every pass re-groups all of it. From the
  first pass that cannot, and for the rest of the recording, each pass
  re-groups 120 turns in all (about four minutes): the most recent ones, at
  least 80 of them, and a few earlier lines of every speaker who said ten
  seconds or more before them, up to six of the lines each was heard longest
  on, so a returning person is grouped with their own earlier lines. Two people
  who sound alike stay two speakers once a change of voice was heard between
  them, as long as each has earlier lines that hold together in the pass. A
  look-alike who said very little before, or whose earlier lines are scattered,
  can come up under a quiet speaker's name, a named one too, and stays there
  until Stop or until the reader moves the lines: that is a known limit
  (LUM-0340), worth recording in the evidence with the minute it began, not a
  defect of this view. So is a person who said one long thing early and little
  else that was heard, then comes back after the window has moved on: they can
  come back under a new speaker until Stop (LUM-0341). Expect far fewer
  lines changing speaker in a long meeting than before, and the same picture in
  a development build as in an optimised one: a development build runs passes
  about 30 times slower and used to re-group so few turns that a long meeting
  showed many extra speakers and most lines under a wrong one while recording.
  A person who still shows as a second speaker holding a minute or more while
  recording is worth recording in the evidence, with the minute it began. The
  pass at Stop looks at the whole meeting whatever the live view showed
  (LUM-0328).
- Renaming a speaker during the meeting keeps their later lines under the new
  name, with one exception besides the limits above (LUM-0330, followed up in
  LUM-0343). When the speaker renamed is the one a returning person came back
  under, the person's next lines can still show their old speaker while
  recording, as do their lines from before the return, until the name holds
  more line time there than the old speaker does: up to six of its longest
  earlier lines and any lines of the return it shows, together. From then on
  the old speaker is folded into the name. Stop saves every line of theirs
  under the name. Moving a line to another speaker by hand is never undone by
  an automatic merge.
- At Stop, the final pass runs before the transcript is saved, over the whole
  meeting however long it is. A meeting too long for one pass (more than
  about 700 turns, about 24 minutes) is decided in overlapping stretches
  that are then tied together (LUM-0328), so lines from any part of a long
  meeting can change speaker at Stop, and two speakers that were one person
  become one. A speaker you renamed is kept when that happens. The lines the
  rename fixed say whose voice the name is: when most of them (four fifths of
  their time) turn out to be one person's together with an unnamed speaker's,
  and the name would otherwise be left with nothing better, the unnamed one
  joins the named one. Lines that only show the name, or that you moved to it
  one by one, count like any other line. A named speaker heard in two distant
  parts of a long meeting stays one speaker, as an unnamed one does, even when
  a line here and there shows another name. Two speakers you named differently
  are not joined across distant parts of a meeting; within one stretch, lines
  you did not fix can still move to whichever of the two holds more. When
  the pass landed in time and no line arrived after it, the log says
  `post-stop speaker pass skipped … the live
  row attributor's final pass already decided every row`, and the saved
  transcript shows the speakers the live view showed last. Otherwise the
  older post-stop pass runs as the safety net and says so.
- `post-stop speaker pass … did not run (attribution_limit)` used to be the
  normal ending of any meeting past about 24 minutes. It is now expected in
  four cases only. The safety net (also the manual action that works speakers
  out again) reads the whole recording into memory, so it refuses a meeting
  whose lines run past 3 hours. A meeting of more than 65,536 lines is refused. So is
  a voice library too large for any pass. And one stretch of an unusually
  dense meeting can run past the pass's work budget, which refuses the whole
  meeting. Anything else is a defect worth recording.
- The final pass at Stop can also take a `Speaker N` away: a group whose long
  lines each had at least 40% of their speech heard as two people talking at
  once is not kept as a speaker (LUM-0311). The lines of a group taken away
  move to a person they clearly match or read `Unknown speaker`. With a voice
  library, such a group stays when the library's naming test approves it as an
  enrolled person when groups form. If it still ends without that person's
  name, it is taken away at Stop as well and its lines read `Unknown speaker`;
  the enrolled person's own lines keep their name (LUM-0315). The live view
  never does this while the meeting runs, so a few lines changing at Stop on a
  real meeting is expected. The
  synthetic five-voice fixture has no overlapping speech: there this rule
  should take no speaker away, and a speaker disappearing at Stop is a defect.
- At Stop, the bar is checked again over the whole meeting (LUM-0318): a
  `Speaker N` numbered early, while the bar was low, that holds less than the
  whole meeting's bar (3% of its line time, at most 20 s) is saved as `Unknown
  speaker`. Its lines keep that speaker underneath, so naming them still works,
  and the open meeting re-reads its speakers once; the later numbers close up,
  so "Speaker 6" can become "Speaker 5". On a long real meeting a few small
  speakers disappearing at Stop is expected. On the synthetic five-voice
  fixture (81 s, every voice well over the bar) no speaker should disappear.
  Named speakers, and a speaker a reader moved a line onto, are never removed
  this way; a speaker whose library name was withdrawn counts as unnamed. The check runs only when Stop's speaker drain finishes in time:
  after a timeout the speakers numbered while recording are saved as they
  were, and the older post-stop pass runs, which does not apply this check
  either.
- At Stop, a small group under that bar can join a shown speaker instead
  (LUM-0324): when its voice is clearly closer to one shown speaker than to
  any other, and none of its lines overlaps that speaker's, its lines take
  that speaker's label. So some `Unknown speaker` lines, and the lines of a
  small speaker numbered early, change to a shown speaker at Stop; on a long
  real meeting that is expected. The older post-stop pass and the manual
  re-derivation of a saved meeting do the same. Named speakers, a speaker the
  reader renamed (during the meeting or afterwards), and a speaker holding a
  line the reader moved stay as they are, and the live view never does this
  while the meeting runs. On the synthetic five-voice fixture every voice is
  well over the bar, so nothing should change this way there.
- At Stop, a quiet speaker under that bar is kept when their voice is clearly
  their own (LUM-0326): they hold at least 10 s of lines, sound unlike every
  shown speaker, and their own turns sound alike. So on a long real meeting a
  person who said little can keep the number they were shown with while
  recording, or gain one at Stop after reading `Unknown speaker` while
  recording; the open meeting re-reads its speakers when that happens. In the
  meetings measured, groups mixing several voices failed the last test and
  stayed hidden. A speaker with a name, or one a reader moved a line onto,
  counts as shown, so a quiet voice that sounds like them stays hidden. The
  older post-stop pass and the manual re-derivation never hide a speaker under
  the bar, so this rule changes nothing there. On the synthetic five-voice
  fixture every voice is over the bar, so nothing should change this way.
- A saved transcript never shows the green `Live` badge or a blinking typing
  cursor, including on the line under the playback head.

To compare against the old grid path on the same fixture, start the app with
`LUMEN_LIVE_ROW_ATTRIBUTION=0`. The headless replay uses
`LUMEN_LIVE_REPLAY_ROW_ATTRIBUTION=1` to run the attributor through the real
buffer and worker, and `LUMEN_LIVE_REPLAY_DUMP=<path>` to write its terminal
rows for scoring.

#### Driving record → stop with no Accessibility grant (LUM-0286)

Pressing Record needed `ax-press.swift`, which needs macOS Accessibility — a
permission the machine's owner grants and an agent must not arrange for itself.
That made the one lane that can prove the post-stop speaker pass fires in the
real binary unreachable for exactly that job.

`LUMEN_TEST_DRIVE_MS` closes it. Added to the replay environment, the app starts
a recording once it has settled, records for that long, and stops — through the
same two functions the buttons call, so entitlement, quota, device selection,
the voice-library seed and the whole finalize sequence run unchanged.

```bash
export LUMEN_TEST_DRIVE_MS=78000        # how long to record
export LUMEN_TEST_DRIVE_SETTLE_MS=6000  # optional; default 4000
```

It is inert unless **all** of these hold, and it says which one failed rather
than doing nothing quietly: the full replay tuple is active, `LUMEN_TEST_AUDIO_FILE`
names a fixture (without one it would record the operator's real room), no
capture is already running, and `LUMEN_TEST_DRIVE_MS` is a positive integer.
It is not compiled into a release build, and `dev_replay_drive.rs` carries a
`compile_error!` that fails the release workflow if that gate is ever removed.

**Set the duration from the fixture's real length.** The file-as-mic plays the
clip once and then parks with no signal while the mixer emits silence, so a
longer drive appends a silent tail the speaker pass will decode and a shorter
one truncates mid-utterance. Record both numbers in the evidence.

**Wait for the pass's own line, not for `recording-finalized`.** The post-stop
speaker pass runs *after* that event and has no wall-clock budget; a harness
that stops at `recording-finalized` truncates the thing under test, and the
truncation looks exactly like a pass:

```bash
grep -E "\[drive\] (ARMED|STARTED|STOPPED|FAILED)|post-stop speaker pass" <log>
```

Note the pass's failure line is `log::info!`, not warn — a severity filter will
hide it.

**Check for a blocked capture before scoring anything.** `subscription_inactive`
or `not_signed_in` yields a recording with no transcript rows, and the pass then
logs `did not run (no_transcript)` — which is correct behaviour and is *not*
evidence that attribution works:

```bash
grep -E "live captions blocked" <log>   # must be empty
```

A test account with no active plan on the local stack produces exactly this.

**Before blaming the account, check the API.** `subscription_inactive` in a
replay run almost always means the desktop never got a *verifiable* entitlement
snapshot — not that the account lacks a plan. `verified_cached_entitlement()`
returning nothing reports as `subscription_inactive`, so three unrelated causes
share one message:

1. **The API is running without `LUMEN_DEV_LIVE_TEST_USER_ID`.** The replay
   bearer then resolves to nobody and every call 401s. Check it directly:

   ```bash
   set -a && . ./.env.replay.local && set +a
   curl -s -H "Authorization: Bearer $LUMEN_TEST_API_TOKEN" \
     "$LUMEN_TEST_API_URL/me/entitlements" | head -c 200
   ```

   `{"error":"unauthorized"}` means the mapping is missing from the **API
   process**, not that the token is wrong.

2. **The API is signing with an ephemeral key.** `dev-cloud.sh` generates a key
   pair into `.dev/cloud/`, exports the private half, and writes the public half
   into `apps/desktop/.env` as `LUMEN_ENTITLEMENT_PUBLIC_KEY`. A hand-started
   `tsx src/server.ts` skips all of that, signs with a fresh random key, and the
   desktop correctly refuses the snapshot. Start the stack through
   `pnpm dev:cloud`, or pass `LUMEN_SIGNING_PRIVATE_KEY="$(cat
   .dev/cloud/signing-private.pem)"` and `LUMEN_SIGNING_KEY_ID=dev` yourself.

3. **The account really is out of allowance** — the only case a grant fixes.
   §5 below is the procedure.

A whole session was once spent concluding the test account had no plan and
routing around it with BYOK. It had a plan the entire time; the API simply had
no replay mapping. Check the curl above first.

#### Capturing what the speaker engine held at Stop (LUM-0333)

A replay of a driven run is only a fair copy of it when the bench is given
what the app's engine was given. To compare the two, ask a development build to
write what its engine held when Stop asked for the last speaker pass:

```bash
export LUMEN_TEST_SPEAKER_CAPTURE=1
```

After Stop has its answer the app writes `speaker-engine-at-stop.json` into the
replay's data root (`LUMEN_TEST_DATA_DIR`) and logs it:

```bash
grep -E "engine held at Stop" <log>   # "wrote what the engine held at Stop: N units, M lines"
```

**Wait for that line before you end the app, and trust the file only if this
run's log has it.** The file is written a moment after the line that says the
recording stopped, so a harness that ends the app on that line can cut it off
(what is left is a `.part` file and no capture). Nothing is written when the
meeting had no lines, when the pass was refused, or when Stop gave up waiting
for it. A recording that starts with the switch on first removes a capture an
earlier recording left in the same root, so a file there is this meeting's
whenever this run's log has the line above.

What the file holds, and what it does not:

- every unit (a stretch of audio the engine listens to as one: the lines of one
  turn, at most 8 seconds): when it starts and ends, and the voice the engine
  heard in it, as numbers;
- every line: an id, when it starts and ends, which unit it sits in, when the
  engine was given it, and the speaker it showed before and after the pass;
- what the speaker-change model heard between units;
- the speakers a reader named (ids only) and the voice library the pass was
  given: profile ids with their voiceprints, and the examples a reader
  rejected;
- about once a minute while the meeting ran: how much line time each speaker
  showed, how many units a pass was allowed to regroup, and how long the pass
  took;
- the name of the voice model the voices came from;
- no transcript text.

A voiceprint is private data. Use the switch only with registered public
fixtures, on a root where no real person's voice is enrolled, and treat the
file like the root it sits in: it stays on this machine and is never committed.
It is written only when all of these hold: a development build, the full replay
tuple (so the data root is a disposable one), and the switch set to `1`.

The replay harness reads the file in two ways. Both are ignored tests of the
desktop crate, run on an optimised test build with the speaker models
installed:

```bash
# 1. The pass at Stop again, from the file alone, then with one input at a
#    time swapped for what the bench hears from the audio file.
LUMEN_LRA_ENGINE_CAPTURE=<root>/speaker-engine-at-stop.json \
LUMEN_LRA_WAV=<fixture>.wav LUMEN_LRA_TRUTH=<fixture>.turn-truth.json \
LUMEN_LRA_CLOCK=<clock> LUMEN_LRA_CLOCK_SCAN=1 \
  <test binary> the_pass_at_stop_from_an_engine_capture --ignored --nocapture

# 2. A whole replay of the app's own lines, each arriving when the app got it
#    and cut into the units the app cut.
LUMEN_LRA_CAPTURE=<root>/speaker-engine-at-stop.json LUMEN_LRA_POLICY=turnkey \
LUMEN_LRA_WAV=<fixture>.wav LUMEN_LRA_TRUTH=<fixture>.turn-truth.json \
LUMEN_LRA_CLOCK=<clock> LUMEN_LRA_SEPARATIONS=1 LUMEN_LRA_APPLY_ABSORB=1 \
  <test binary> live_row_attribution_replay --ignored --nocapture
```

The first one fails if repeating the pass from the file does not give the
app's speakers back: the file is then incomplete, and nothing else it prints
can be trusted. The second one fails if it did not cut exactly the app's units,
and refuses any policy but `turnkey`. Its line `against the app` says on how
much of the line time it ends under the same speaker as the app.

When the two still differ, the first command can say why. Give the second one
`LUMEN_LRA_ENGINE_CAPTURE_OUT=<file>` so that the replay writes what its own
engine held at Stop, then give that file to the first command as
`LUMEN_LRA_REPLAY_CAPTURE=<file>` (with the same clock). It then puts the
file's voices, the file's speaker changes and the replay's live history into
the pass on the app's capture, and says how far that ends like the replay. On
the two-hour meeting it ended exactly like it, which left the voices and the
live history as the only two causes of the difference.

**Give both commands the clock, or every figure is wrong.** In a driven run the
app's clock is not the audio file's clock, for two reasons:

- the app is already streaming while it loads the file, so every line sits
  later than its audio by the loading time: about 0.2 seconds for a short
  clip, 4 to 6 seconds for a meeting of 40 minutes to two hours;
- the stream loses whatever the app has to drop while it reconnects, so the
  lines after that sit that much earlier again. LUM-0335 found about four
  seconds at each hour of a managed Soniox session.

Read on the app's clock, the file gives the voice of whoever spoke a few
seconds later, and the reference keeps the file's time, so the score is wrong
as well. The saved result of one two-hour public meeting read 72% of speech
under the right speaker on the app's clock and 88% on the file's.

`LUMEN_LRA_CLOCK` says how far the app's clock ran ahead of the file:
`<lead_ms>` for one lead through the whole run, or `<from_ms>:<lead_ms>,...`
when it changed. Each lead holds from that time of the app's clock until the
next, and a lead may be negative. Both commands move the capture onto the
file's clock before they do anything else.

To find the clock, run the first command with `LUMEN_LRA_CLOCK_SCAN=1` and no
clock. For every ten minutes of the meeting it prints the lead at which the
voices the app heard are most like the file's, and how alike they are there (a
cosine: 1.000 for the same audio, 0.98 or more on average when the lead is
right). A lead that steps from one stretch to the next
means the stream lost audio in between: find the moment in the app's log (a
reconnect) and give it as the next `<from_ms>`. Then run it again with the
clock set. Every stretch should agree with the clock within about 0.2 seconds,
and the line `voices heard by both` should show a cosine of 0.97 or more at
the middle. On
the synthetic five-voice fixture the lead was 200 ms; on a two-hour meeting it
was `0:6310,3610180:2510,7220380:-1720`.

#### Background replay variant (LUM-0237)

When a person may be working on this machine, add `LUMEN_TEST_BACKGROUND=1` to
the replay environment above. With the full replay tuple present, the app then:

- sets macOS activation policy **Accessory** at setup — no Dock icon;
- parks the main window small (960×640) in the bottom-right corner of its own
  monitor's work area instead of the config's maximized front-and-center;
- skips `set_focus()` in `open_pulse_window`, `focus_main_window` (reached on
  every stop, not only on clicks), and `show_overlay_window` (windows still
  `show()` so window-id screenshots keep an observation surface).

**The app still activates exactly once, at launch.** The windowing layer
activates the process programmatically when the event loop starts, Accessory
policy permits that, and the framework exposes no switch for it. Everything
after launch is focus-free. Gate the launch itself on the idle check below;
after launch no further idle gating is needed for app-caused focus.

The variable is meaningless without the replay tuple, and release builds cannot
contain the behavior. Two consequences to know before using it:

- **The instance cannot be fronted by clicking a Dock icon** (there is none).
  Front it deliberately by its pid with
  `swift scripts/agents/native-lane/front-pid.swift front <pid>` if an operator
  needs to look — that is not a hang. A window other windows cover fully stops
  painting (its fade-in never runs), so its window-id screenshots come out
  blank while the accessibility tree still shows every control: when the Mac
  has been idle for at least ten minutes — check immediately before, with
  `ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {print int($NF/1000000000); exit}'`
  (seconds since the last keyboard or pointer input) — record the frontmost pid
  with `front-pid.swift who`, front the replay pid, take the screenshot, and
  front the recorded pid again. Never do it while a person is using the Mac.
- Drive and observe it only with the no-focus mechanics in Part I §3a:
  pid-scoped AXPress for Start/Stop and `screencapture -l<windowid>` for
  observation. This lane emits **no pointer or keyboard events at all**.

For the control plane, the replay bearer mapping (`LUMEN_DEV_LIVE_TEST_USER_ID`)
lives only in the API process environment and dies with it (the verifier map is
built once at server start). If the running API rejects the bearer with 401 and
you must not restart it, start a **dedicated second API instance on its own
port** — never through `scripts/dev-cloud.sh`, which rewrites the desktop,
dashboard, and landing `.env` files and would silently repoint the owner's
normal apps. Start the API package directly with `PORT=<free port>`, the replay
mapping, and the persisted `.dev/cloud` signing keys, then point the replay
desktop at it via `LUMEN_TEST_API_URL`. Accept the instance only when an
entitlements read with the replay bearer returns 200 **with a plan**; an
in-memory instance leaves the test account planless and the run stops there
honestly.

### 2. First-run and sign-in

1. Complete only the intended first-run options.
2. For managed cloud tests, use the embedded sign-in and normal Supabase flow.
3. Use the first-run trial action only if the account/device is eligible.
4. Confirm the first-run page shows the refreshed plan before finishing.
5. If continuing local-only, mark managed transcription, recap, and Assistant
   test legs as not runnable rather than pretending local UI proves them.

### 3. Desktop map

The primary sidebar surfaces are:

- **Live** — recording setup, Start recording, active recording status, and
  recent meetings;
- **Meetings** — saved meeting library and cross-meeting Ask panel;
- **Speakers** (Speaker Studio) — voice library, profile history, rename,
  merge, unlink, delete, and acoustic diagnostics. A voice enters the library
  when a speaker is named in a meeting. On a profile, **Delete…** opens a
  confirmation and merging sits behind **Same person as another profile? Merge
  them**; **Reset all voice data** is its own section at the end of the page,
  with its own confirmation. **How Lumen identifies voices** is open while the
  library is empty and a one-line toggle once it has voices (LUM-0302);
- **Automations** — post-meeting automation settings;
- **Settings** — General, Cloud & sync, Devices, Transcription, Recap,
  Appearance, Storage, Help, and About.

On **Live**, configure **Microphone**, **Spoken language**, optional **Recap
defaults**, **Capture system audio**, and the meeting-mute privacy option before
starting. Microphone and spoken language lock during recording; system audio
can be toggled during a live session.

#### Transcript backup setup and reinstall

When pending sync reports **Unlock transcript backup**, the header cloud control
and the **Open Transcript backup** link in Cloud & sync open and focus this
section, including when its state loads slowly. The warning has no progress
spinner. Opening it only navigates; it must not submit a passphrase or start
setup, unlock, or reset. Offline, signed-out, paused, and conflict states keep
their own guidance. An unrelated error containing “locked” must not open recovery.
Verify the warning and both links in daybreak and a dark theme with synthetic
state. Locked transcripts remain queued while other eligible changes can sync. They
must not prevent downloads once the uploadable backlog has fallen to the
pull-deferral threshold or below; entering the recovery passphrase through the existing
controls wakes transcript sync again.

In **Settings → Storage & backup → Transcript backup**, a device without a local
key offers **Unlock** and **Set up backup**. For a synthetic account that has
never configured backup, choose **Set up backup**, enter and repeat the recovery
passphrase, then **Save recovery passphrase**. For a reinstall, choose **Unlock**
and enter the passphrase set on the previous device. Setup checks the remote
account before creating a key; a failed lookup or existing backup must leave
the device locked. Do not use **I have lost my passphrase** or acknowledge
permanent loss merely to initialize a new account.

Verify both routes in daybreak and a dark theme, including keyboard focus,
short or mismatched passphrases, saving/disabled controls, and failure feedback.
Use only a disposable synthetic account and data root; native IPC and cloud
round trips require the native lane, not browser mock evidence.

### 4. Audio-source matrix

Run sources independently before mixing them:

| Leg | Microphone | System audio | Fixture delivery | Purpose |
| --- | --- | --- | --- | --- |
| Deterministic replay | File-as-mic active | Off | Guarded WAV source at realtime pace | Accuracy, speaker, persistence, recap, Assistant |
| Physical mic | Selected device, unmuted | Off | Speak a synthetic script | Permission, device selection, mute/pause, local acoustics |
| System only | Muted or meeting-mute privacy on | On | Play registered fixture through system output | ScreenCaptureKit and remote-participant path |
| Mixed meeting | Explicit mic state | On | Synthetic local speech + registered system fixture | Mixer alignment, echo, privacy, overlap |
| Silence | Muted | Off | No audio | Honest empty state, bounded Stop, no invented transcript |

Do not play a fixture through speakers during file-as-mic replay. That can feed
the same signal twice and contaminate both the mic and system paths.

### 5. Start, observe, pause/mute, and stop

1. On **Live**, verify the vendor indicator, microphone, spoken language,
   system-audio state, and recap defaults.
2. Select **Start recording** (keyboard shortcut shown by the UI: `⌘N`).
3. Confirm the Pulse window opens and shows **Recording**, a running timer, and
   the intended provider label.
4. Observe the signal track and capture-progress strip. Record time to heard
   audio, first partial, first stable final, and first identified speaker.
5. Verify Pulse opens with **Captions already expanded** and the window sized to
   the transcript — captions are the default disclosure (LUM-0196), so a session
   must never open onto an empty shell. Each caption's time sits beside its
   text on one row, and a wrapped caption's rows line up (LUM-0302). Then
   verify new rows append without
   losing, duplicating, or reordering words. Late acoustic evidence can split a
   mixed-speaker row at a word boundary: compare the complete text before and
   after, check that each part has the correct owner, and confirm stale updates
   do not restore the original mixed row. If the engine withdraws an unsupported
   name, that source text must appear without a speaker name even when adjacent
   text shares its backend turn. A later source-supported correction names only
   the affected text; continuing partials must not rename or duplicate it.
   Leave the window alone for the whole recording: the captions must stay on
   the newest line throughout, with no **Jump to bottom** pill, and a growing
   line must stay in view as its words arrive. A pill that appears while nobody
   touched the window is the LUM-0294 defect returning (the list shrinks and
   regrows at every committed caption; that change of size was once read as the
   reader scrolling up). Press `Space` on another control that leaves capture
   running, such as **Keep on top of other windows** (press it again after),
   while captions arrive: the captions must keep following. (Not **Pause
   recording**: once capture pauses, no caption arrives to test anything.) Click
   a caption — for example to change its speaker — while captions arrive: they
   must keep following, because a click is not a scroll (a press on the
   scrollbar, or dragging a text selection, does count). Then
   scroll up with the trackpad, the keyboard (after clicking the captions) or
   the scrollbar, even a short distance: **Jump to bottom** appears, and new
   captions must not pull the view back down. Scrolling back to the bottom —
   including a trackpad flick whose momentum carries on once it gets there —
   or pressing the pill, follows the newest line again, and the pill must not
   come back at the next caption. These reader checks need real input, so run
   them in the watched lane; the background lane sends none.
   Collapse **Captions** and confirm the window shrinks to the compact HUD, then
   stop and start a new recording: the rebound shell must come back **expanded**,
   because the Pulse webview is built once and only hidden, so a disclosure left
   collapsed would otherwise persist into the next meeting.
   If the stream was refused for the sign-in precondition (signed-out run), the
   top banner and this expanded pane's placeholder both carry a **Go to Cloud &
   sync** button — see item 6 under "Verify in both states" below for the full
   check, including which lane it must run in.
6. Open **Details**. Verify Input, Language, System audio, waveform, and privacy
   controls match the start state.
7. Test **Mute microphone** / **Unmute microphone**. With a physical mic, the
   signal and new mic-derived text should respond; system audio must continue
   if enabled.
8. Test **Pause recording** / **Resume recording**. Capture pauses without
   creating a second session. Pulse, main captions and session badges read
   **Paused**; an empty caption panel must not say **Listening…**. The recording
   timeline continues during pause (the audio contains silence), so the timer,
   notes and playback positions stay aligned. Resume restores the live badge
   without remounting captions or changing the disclosure choice.
9. If system audio is in scope, toggle **Capture system audio** once mid-session
   and verify an explicit success or actionable failure. Do not change the
   microphone or spoken language mid-session; those controls intentionally
   apply to the next recording.
10. Select **Stop recording** once. Confirm **Stopping…** appears, duplicate
    presses are disabled, tail audio is finalized or marked incomplete, and the
    app reaches the saved meeting within the ticket's bound. While audio is
    finalizing, session details and expanded main captions say **Saving recording…**.
    The last known elapsed time remains visible; playback must not report a
    missing file merely because saving is still running. After finalization,
    the open session refreshes its Length and playback without navigation.
    A save failure shows its error on that session, never on another session.
    Navigate away and reopen it: the persisted recording failure must still show
    **Recording could not be saved**, retain the measured Length, and stop
    displaying Saving. Repeat with the finalization event deliberately missed
    in the test harness. A recap error alone must not claim audio saving failed;
    an interrupted audio recording is shown as unsuccessful. Saved is emitted
    only after recording metadata and meeting duration commit together. If a
    new recording starts while the previous one is saving, Home switches to the
    new recording and the previous completion cannot hide it. Notes entered in
    the finishing session have no live timestamp; active or paused notes anchor
    only to their own recording's elapsed time. Check Paused/Saving in the
    Audio Playback transcript too, not only the Transcript tab.
11. If Stop exceeds the bound, preserve the UI state and logs. Do not force-quit
    until the failure evidence is captured and the run's privacy boundary is
    safe.

Check a session longer than an hour: live, caption and playback clocks use
**1:01:01** for 3,661 seconds, retain seconds at every tick, and show **00:00**
for a known zero. Session-list summaries may remain compact (for example
**1h 1m**). An unknown duration is a dash, not an invented zero.

The main **Live** surface also shows the active recording and can reopen Pulse
through the **Recording · time · Open live** control.

While a meeting is capturing, the main window also carries a **Live captions**
section above the cockpit grid. It opens **expanded** when recording starts
unless the user has already chosen otherwise during this app session. It stays
visible while saving and disappears after completion; the disclosure remembers
the user’s choice for the rest of the app session. Expanding mounts
the transcript — collapsed, it is not rendered at all, so a collapsed pane is
not evidence that captions are flowing.

Verify in both states:

1. Collapsed while recording: the header is present, reads **Live captions ·
   Show**, exposes `aria-expanded="false"`, and no caption row exists in the
   document.
2. Expanded: rows appear for the active meeting, follow the live tail for the
   whole recording, and scroll inside the pane rather than growing the page.
   Only scrolling up — trackpad or wheel, keys, dragging the scrollbar, touch —
   stops the follow and shows **New captions below**; returning to the bottom
   or pressing it follows again (LUM-0294).
3. Against Pulse, with both open: row text, speaker labels, and terminal state
   must agree. They read the same transcript store, so a divergence is a real
   defect, not two views of different data.
   Check a late speaker-boundary correction in both panes: the words remain
   complete and ordered, corrected parts appear in time order, and manual
   speaker edits remain protected. Compare the saved transcript again after
   post-recording speaker processing finishes; a correct live result does not
   establish that the saved result is correct.
4. Not recording: the section is absent and the landing surface is unchanged.
5. Backend refused the stream (no plan, no minutes, no vendor): the header reads
   **Captions off · Why**, and expanding shows the same reason Pulse shows —
   not an empty transcript. This is the state to check first when a run has no
   captions, and it is worth checking on purpose: a surface that reuses the
   transcript component inherits its "Listening…" empty state unless it is told
   the stream was refused.
6. Signed-out refusal specifically (LUM-0236): this main-window pane shows
   **Go to Cloud & sync** next to the reason. Pulse shows the same sentence
   with its own **Go to Cloud & sync** button in *two* places at once —
   Pulse's always-visible top banner, and (when Captions is left expanded,
   the LUM-0196 default) the expanded captions pane's own empty-state
   placeholder — since the latter substitutes for the whole transcript view
   and is not dismissible the way the top banner is. Verify all three read
   the identical sentence. Click each Pulse button in turn and confirm the
   **main window** comes forward already on **Settings → Storage & backup**.
   **Run this specific check in the watched lane, not the background lane**:
   `focus_main_window`'s LUM-0237 guard deliberately skips `set_focus` while
   a background replay is active, so the main window never comes forward in
   that lane and the check fails by design there — it is not evidence of a
   defect.
7. Any other refused-stream reason (plan limit, minutes exhausted, vendor
   unreachable, …): confirm **no** "Go to Cloud & sync" button appears
   anywhere — Pulse's banners and this pane all read the reason without an
   affordance, since that remedy is specific to the sign-in precondition.

### 6. Transcript and speaker correction

Open **Meetings**, select the saved meeting, then **Transcript**.

1. Compare visible chronological text with the registered reference. Score the
   persisted final transcript, not partials.
2. Compare expected, visible, and persisted speaker count. Record unknown,
   provisional, auto-corrected, and durable states separately.
3. Select a speaker name on one transcript line. Its accessible name is
   “`<current label>. Change speaker`”. A line's own actions — export a clip,
   edit the text, change its speaker — appear at the right end of the line
   when the pointer is on it or keyboard focus reaches them (Tab from the
   line's time); a touch screen shows them beside the time. They must never
   cover the line's words, every one must show a focus ring, and none may be
   missing from the tab order when hidden (LUM-0302). While a line is being
   edited its toolbar is hidden. Surfaces with no line actions — the recording
   window, the captions overlay, Home live captions, the Audio tab — show no
   toolbar and keep no margin for one. The text itself is in the normal text
   colour; only the speaker's name and avatar carry their colour. A live line's
   **Live** pill follows its words, so they do not move when the line finishes.
   A saved transcript opens at its first line with no **Jump to bottom** pill;
   the pill appears only after you have been at the end and scrolled away. A
   live transcript opened away from its end (a citation link) offers **New
   captions below** at once.
4. In the quick picker:
   - assign only that line to another meeting speaker;
   - assign it to an unlinked voice-library profile;
   - type a new name, then choose **Save** (or press Enter) to create the
     intended correction;
   - cancel with `Escape` and verify no change.
   Opened from the speaker button of a line of a numbered speaker nobody has
   named yet (“Speaker 3”), **Apply to every line from Speaker 3** starts
   ticked: a typed new name (Save or Enter) names them on every line at once,
   with no confirmation, and is announced (LUM-0306); picking a person already
   in the meeting or the library, or typing a name someone else has, still asks
   once first. On a named speaker's line with the box ticked, a typed name asks
   once too. Opened on a named speaker's line, from a
   paragraph header, or from a slice of a line (**Correct a part**) it starts
   unticked. Each
   person appears once — a voice-library profile named like someone already in
   the meeting is not listed again — and **Mark unidentified** sits below the
   list, never over its last names (LUM-0302). An unnamed chip in the speaker
   row shows a pencil; its accessible name is “Name Speaker N”. Closing a
   chip's rename field with `Escape` or Enter leaves focus on the chip.
5. Verify the corrected line persists after navigating away, reopening the
   meeting, and restarting the isolated app.
6. Verify an existing-name collision asks before merging identities. Never
   accept a merge merely to make a metric look better.
7. Use the session speaker-management panel for cluster-wide correction. Its
   “voices needing a name” queue must distinguish a genuinely unknown voice
   from a confidently numbered but unnamed speaker.
8. Confirm correction success is announced once and focus returns to the
   trigger. Check that unchanged transcript rows retain visual identity rather
   than repainting the whole meeting.

**Stable captions with revised speakers (LUM-0287).** New recordings preserve
original caption text and position when later acoustic evidence splits ownership.
The caption may show **Multiple speakers**, with a separate horizontal strip of
speaker names and times. Each control is named **Correct <speaker> at <time>:
<text>**. Unknown portions say **Unidentified speaker**; the mixed header does
not assign the entire caption to one person.

Check the main transcript, Home live captions, Pulse and caption overlay in both
Daybreak and a dark theme. Capture a caption before and after late ownership
arrives: text, punctuation, spacing and its document position must stay fixed.
Check a narrow window, keyboard focus, disabled correction, and a caption with
both identified and unidentified portions. Use a portion's correction control,
then confirm overlapping speech by somebody else was not reassigned. After Stop,
confirm neighbor-based processing has not filled explicitly unknown portions;
fresh evidence from their own audio or a manual correction may resolve them. Reopen the
saved meeting and confirm both text and corrected ownership persist. A manual
text edit deliberately retires the original caption grouping; failed edits must
leave both text and grouping unchanged. Existing recordings without presentation
lineage keep their prior display behavior; they do not prove this new flow.

**A saved transcript can be worked out again (LUM-0224).** Above the first line
of any saved meeting that has rows, both the Transcript and Audio Playback panes
carry one muted strip: it says who said each line was decided while the meeting
was recorded, and offers **Work out the speakers again**. That action replays
the meeting's own saved audio through the engine in the current binary and
rewrites `speaker_id` and `turn_key` for that meeting only.

This strip replaced an earlier statement that said Lumen never listens to the
recording again. That sentence was true until this action existed; if you see it
anywhere, you are on an old build.

Treat the pre-run half as a scoring rule, not decoration. Reopening a meeting
recorded before a speaker fix can only ever show the pre-fix result **until the
action has been run on it**, so a reopened old meeting is not evidence about a
fix. Score a fix against a meeting recorded after the binary that contains it,
or against an old meeting you have re-derived on purpose. Three rounds of
debugging were lost to this exact mistake.

Check during a run:

1. On a saved meeting with transcript rows, the strip is present above the first
   line on both the **Transcript** tab and the **Audio Playback** transcript
   pane.
2. While recording, it is absent everywhere — the live transcript really is
   live, and Pulse, the caption overlay, and Home captions never carry it.
3. On a meeting whose recording was cleaned up, the strip states that reason in
   place of the button, rather than offering an action that can only fail.
4. Press it on a meeting you corrected by hand first. Every line you corrected
   must read exactly as you left it afterwards, and the outcome must say how
   many were kept. This is the requirement that destroys trust if it is wrong,
   so check the actual lines, not only the count.
5. Press it twice. The second run must report that nothing changed, and the
   meeting's position in the session list must not move.
6. Press **Stop** midway. The transcript must be exactly what it was, and the
   outcome must say the run was stopped — which is a different sentence from
   "nothing changed".
7. The outcome is announced once, when the run ends. Nothing is announced while
   it is working. Focus stays on the control across the whole run, so a keyboard
   user is never dropped back at the top of the document.
8. The strip stays legible at 400% zoom, wrapping to stacked lines rather than
   scrolling the transcript sideways, in `daybreak` and at least one dark theme.
   Check the button's focus ring in both.

For learning/matching:

1. Use only synthetic voices you control or corpus uses explicitly permitted by
   the registry. Public corpus publication is not consent for biometric
   enrollment.
2. Correct a consented synthetic speaker to a named test profile.
3. Record whether learning was offered/permitted, the created/updated profile,
   and its confidence/source—never retain the voice vector in evidence.
4. Start a new isolated test session with the same consented voice and test
   match, non-match, lookalike, and negative-correction behavior.
5. In **Speakers**, verify profile name, linked sessions/speakers, rename,
   unlink, merge confirmation, and delete behavior. Destructive **Reset all
   voice data** is outside an ordinary run; use only on a disposable root with
   explicit authorization.

### 7. Recap and templates

Open the saved meeting's **Recap** tab.

1. Wait for diarization/summarization to finish or for an explicit failure. An
   empty recap must never be accepted as an ordinary success.
   A warning banner above the recap is a success with a known loss, not a
   failure: record its exact text. It may say one or more of: that a section
   ran past its length and its last points were left out (the model's retry
   could not shorten it); that a section had a point Lumen couldn't link to a
   moment in the meeting and it was left out (the retry did not fix it); or
   that an action item named a speaker label such as "S1" and its owner now
   reads "Unassigned". Key timestamps are saved with a recap but not shown in
   the tab; one that pointed past the end of the meeting, or had no label, is
   now left out instead of failing the recap (LUM-0317), so the log may say
   "left out N key timestamp(s)".
2. Check meeting title/context, overview, decisions, action items, owners,
   and uncertainty against human-labelled truth. (Key timestamps are not shown
   in the tab, so they cannot be checked here.)
3. Turn evidence timestamps on and click every consequential claim. Verify the
   selected transcript span actually supports the claim, including negation,
   modality, speaker, time, and value.
4. Change recap **Language**, **Template**, and length/detail controls, then
   select **Regenerate** once. The button must prevent double submission.
5. Run built-in templates plus a valid custom template. For a custom template,
   test required title, session context, sections, evidence policy, and an
   intentionally incomplete definition. Incomplete templates must be rejected
   with an actionable message.
6. Compare concise, standard, and detailed results without requiring wording
   identity. Score labelled facts: decision/action/owner recall, contradiction,
   unsupported claim, evidence validity, and omission.
7. Toggle **Timestamps** in the recap toolbar (pressed = timestamp badges
   shown) and copy the recap. Confirm pasted prose does not leak raw internal
   citation markers.
8. Reopen the meeting and verify the selected recap version/template metadata
   persists. Existing recaps keep their settings until regeneration.

### 8. AI Assistant

Select **AI Assistant** from the session header.

Use a fixed question set tied to the registered truth:

- one directly answerable fact;
- one decision and its owner;
- one chronology or comparison question;
- one correction-sensitive speaker question;
- one absent-topic control that must abstain;
- one misleading premise or contradicted claim;
- one question whose answer is uncertain/conditional in the transcript;
- one follow-up that tests conversation context without letting old evidence
  answer the new question.

For each answer:

1. Record exact question ID, not private free-form context.
2. Verify every citation lands on text that supports the answer.
3. Verify unsupported questions return an honest “not found”/refinement path,
   not an invented answer.
4. Test **Retry with evidence**, **Edit question**, **Copy answer**, **Save to
   notes**, **Helpful**, and **Needs work** where shown.
5. Confirm one failed or negative answer does not contaminate the next turn.
6. Record false answer, false refusal, citation error, and evidence-verifier
   rejection separately. A safe refusal is not automatically accurate, and a
   cited answer is not automatically supported.

Repeat the labelled recap/Assistant matrix for every configured recap/chat
model route required by the ticket. Realtime STT vendor coverage does not imply
recap/chat model coverage.

---

## Part IV — Labelled audio and all-vendor execution

### 1. Where fixtures live

- Small redistributable excerpts: `fixtures/audio/`, with committed attribution
  and checksums.
- Larger downloaded/generated corpora: `.qa-fixtures/` (Git ignored).
- Download cache: `${XDG_CACHE_HOME:-~/.cache}/lumen/eval/`.
- Public model cache: `~/.lumen/models/`.
- Never place evaluation material beside private app data under `~/.lumen/`.

Registered suites include:

- LibriSpeech sequential 20-speaker excerpts for high-cardinality clustering;
- LibriSpeech exact reader 1089 plus mild and severe adverse mutations for
  WER/CER, partial stability, and graceful degradation;
- a three-reader alternating live fixture for turn/speaker convergence;
- FLEURS Bengali `bn_in` for Unicode-safe WER/CER and language behavior;
- AMI ES2004a for natural overlap-aware diarization;
- AMI/QMSum fixtures for recap and Assistant decisions/actions/evidence.

Before using a local generated file, record its registry ID, source utterance
IDs, transformation version, SHA-256, duration, sample rate, channels, and
reference boundary.

### 2. Fixture preparation and scoring

Speaker gates:

```bash
bash scripts/speaker-harness.sh
```

Transcription/meeting-intelligence fixture generation and tests:

```bash
node scripts/transcription-qa/build-ami-speaker-truth.mjs
node scripts/transcription-qa/build-qmsum-fixture.mjs
pnpm transcription:qa:test
```

Direct vendor probe and offline comparison use the API package's
`live:probe`/`live:score` scripts. They do not currently implement `--help`.
This is an English example using the registered 1089 fixture and its exact
selected-waveform reference. **Do not add `--seconds`** unless you also supply a
reference written for exactly that window: the reference describes the whole
20 s waveform, so feeding a prefix makes every unplayed word count against the
vendor. A documented eight-second form of this command reported WER 0.510 for
Speechmatics when the transcript was a word-exact prefix of the reference and
0.510 was simply the share never played. The probe now refuses that combination
rather than printing the number.

```bash
mkdir -p .qa-fixtures/live-probe
set -o pipefail
pnpm --filter @lumen/api live:probe -- \
  --vendor all \
  --file .qa-fixtures/generated/live-probe-exact-1089.wav \
  --reference .qa-fixtures/generated/live-probe-exact-1089.reference.txt \
  --chunk-ms 100 \
  | sed -n '/^{/,$p' \
  | jq --arg fixture ".qa-fixtures/generated/live-probe-exact-1089.wav" \
      '.fixture.path = $fixture' \
      > .qa-fixtures/live-probe/1089-all.scrubbed.json

pnpm --filter @lumen/api live:score -- \
  .qa-fixtures/live-probe/1089-all.scrubbed.json \
  --out .qa-fixtures/live-probe/1089-all.score.md
```

The probe resolves `fixture.path` to an absolute local path in its raw JSON.
The `jq` stage above replaces it before anything is retained; do not redirect
an unsanitized probe result or use the probe's `--out` option for publishable
evidence. Before attaching or copying either retained file, verify both:

```bash
if rg -n '(/Users/|/home/|[A-Za-z]:\\\\Users\\\\)' \
  .qa-fixtures/live-probe/1089-all.scrubbed.json \
  .qa-fixtures/live-probe/1089-all.score.md
then
  echo "BLOCK: owner-local path remains in evidence" >&2
  false
fi
```

The `all` probe must contain three result objects with `status: "passed"`, one
each for `speechmatics`, `soniox`, and `elevenlabs`; command exit zero is also
required. A missing key or failed leg makes the probe fail. Keep the report
under the ignored `.qa-fixtures/` tree until its privacy check passes.

### 3. Native file-as-mic behavior

The debug source replaces only `cpal` microphone capture with a WAV read at
10 ms real-time ticks. The real mixer, ring, acoustic tap, live vendor route,
transcript buffer, persistence, speaker engine, post-meeting recap, and
Assistant remain in path. It parks after the fixture ends until the operator
selects Stop.

Preflight the disposable root before Record:

- zero meetings;
- zero voice profiles/identifiers;
- replay mode shown as intentionally isolated;
- cloud library pull/push disabled;
- real entitlement/routing/quota readback succeeds;
- intended fixture and vendor shown;
- system audio off.

If any pre-existing meeting or voice appears, reject the run and create a new
root. Isolation from the normal profile does not make a reused test database
clean.

**A new root does not by itself give a clean slate, and this preflight as
written cannot be satisfied by creating one.** Measured 2026-08-20: a replay
instance launched on a freshly created `mktemp -d` root, with
`LUMEN_TEST_REPLAY=1` active and the guard line
`debug live replay: cloud library sync disabled` in the log, still presented 32
voice profiles, 374 sessions and 14h57m of speech on the Live surface. The
account's session history arrives from the control plane; the disabled sync is
the *voice library*, which is a different thing.

Isolation of the local database was verified and is sound — `lsof` on the
replay process showed it holding only the disposable root's `lumen.db`, never
`~/.lumen/lumen.db`. A 4 KB main file is not evidence of an empty database
either: SQLite in WAL mode keeps the content in `lumen.db-wal` until checkpoint,
which was 1.68 MB.

So before recording, establish **whose** sessions those are. If the replay
credentials authenticate as a personal account, stop and fix the account rather
than the root — recording will write real usage against it. If they are the test
account's accumulated fixture runs, the preflight's intent is met and the run
may proceed. Either way, record which it was in the evidence.

**Bringing the right window forward.** A dev replay build and an installed
`/Applications/Lumen.app` share the bundle id `app.lumen.desktop`, so activating
by bundle id can front the wrong one — and the wrong one is the operator's real
database. Front the replay instance by its process id instead, through the
Accessibility permission the lane already holds:

```bash
previous=$(swift scripts/agents/native-lane/front-pid.swift who)
swift scripts/agents/native-lane/front-pid.swift front "$REPLAY_PID"
# … observe …
swift scripts/agents/native-lane/front-pid.swift front "$previous"
```

and confirm the window is the intended instance by its content before any
click. Right before each `front`, confirm the pid is still the process you mean
(`ps -p "$pid" -o comm=`): a pid that exited can be reused by another app. Skip
the restore when `who` printed `-1` (no app was in front). Better still, have
the operator quit the installed app for the duration.

Do not use `osascript … System Events … set frontmost` for this: it needs the
terminal to hold an Automation grant for System Events. Without one (measured
2026-09-30) the call waits two minutes, fails with -1712, and may flash a
consent prompt on the person's screen.

**Activation by process id is not enough, and a screenshot will not tell you.**
Measured 2026-08-20: with a replay instance running and fronted by its own pid,
screenshots still captured the installed app's window, and three defects were
written up against the wrong instance before `ps` revealed both were running.
The installed build was older, so it showed a stale error the code under test
had already fixed — the observations looked like real regressions and were not.

Before trusting any screenshot in this lane, prove which instance you are
looking at:

```bash
ps aux | grep -E "[t]arget/debug/lumen$|[L]umen.app/Contents/MacOS"
```

If both appear, **stop and have the operator quit the installed app.** No amount
of care with activation substitutes for there being only one. If that is not
possible, confirm every observation against something only the instance under
test can show — a session count on a fresh data root, or a string your build
changed.

Run the single-instance proof **before every observation batch**, not only at
launch — an installed app can start at any time. In the background lane, pair
it with `winlist.swift <pid>` so every screenshot is taken from a window id
that belongs to the proven replay pid.

### 4. Headless real-vendor desktop core

Two files, both `#[ignore]`d, both spending real vendor money on every run:

- `apps/desktop/src-tauri/src/transcription/live_vendor_session.rs` — three
  baseline legs, one per vendor, on clean audio.
- `apps/desktop/src-tauri/src/transcription/live_vendor_conditions.rs` — nine
  condition legs, three per vendor, on degenerate audio.

Both run the same `TranscriptionHandle` the app uses, a real ring, a real
acoustic tap and embedding worker, and the labelled four-reader fixture at
real-time pace. The whole fixture is **32.0 seconds** (four readers of 8.000 s);
the baseline legs stream all of it and the condition legs stream the first 30 s.

#### Spend is opt-in, and a missing key is a failure

Two switches must both be thrown before a single vendor session is bought:
`--ignored` on the command line, and `LUMEN_LIVE_VENDOR_LEGS=1`. **The opt-in
gates every source, the exported environment included** — a key you exported for
some other reason is not consent to spend, so a bare `cargo test -- --ignored`
cannot bill you however your shell is set up.

With the opt-in set, a leg resolves its key from the environment first, then
falls back to the repo `.env` files (`.env`, `apps/desktop/.env`,
`apps/desktop/src-tauri/.env`, later overriding earlier). Setting a vendor
variable to empty (`LUMEN_SONIOX_API_KEY=`) means *this vendor is off* and is
never overridden by a file.

A leg that was asked for and cannot find its key **panics**; it no longer prints
`skip:` and returns, so cargo can no longer exit zero on a run that measured
nothing. Note what that means for an empty variable: it disables the *key*, not
the *leg*. Running a leg whose vendor you blanked gives you a red run, not a
skipped one — deselect it with a test-name filter instead.

#### Baseline legs

```bash
cargo test --config 'env.LUMEN_LIVE_VENDOR_LEGS="1"' \
  --manifest-path apps/desktop/src-tauri/Cargo.toml --bins \
  transcription::live_vendor_session -- --ignored --nocapture --test-threads=1
```

Keep `--config 'env.…'` even when the three keys are already exported — the
opt-in gates the environment too, and without it every leg panics on a missing
key. Its one alternative is exporting `LUMEN_LIVE_VENDOR_LEGS=1` yourself. A
complete run must contain exactly these three result lines, each with nonzero
`rows`:

```text
[live speechmatics] rows=...
[live soniox] rows=...
[live elevenlabs] rows=...
```

Since 2026-08-27 the lane installs a stderr logger (nothing in the test binary
installed one before, so every `log::info!` from the adapters was silently
dropped — including the LUM-0227 token-whitespace-shape answer a live Soniox
leg exists to read). Expect `INFO: [...]` lines interleaved with the result
lines — `[speaker-engine] acoustic-first cluster ...`,
`[speaker-embedder] ...`, and once per Soniox stream end
`[soniox] token whitespace shape (LUM-0227): total=... leading=... trailing=...`.
They are diagnostics, not failures; a leg still passes/fails on its result
lines and assertions.

Record rows, characters, unattributed rows, and durable speakers versus
four-speaker truth from those lines. The harness also prints `session_elapsed`,
which is the wall clock from the first sample fed to the streamer having
stopped; **it is not first-row latency and must never be reported as one**.
The summary lines do not timestamp a row at arrival. Use the direct protocol
probe for vendor partial/final timing and native interactive observation for
visible first-row timing — or, for "how long after the words does a line and
its name arrive", the LUM-0309 options below.

**Timing a vendor setting (LUM-0309).** Test-only switches, all off by default:

- `LUMEN_LIVE_SONIOX_ENDPOINTING=managed|aggressive` on the Soniox meeting leg
  (`soniox_meeting_attribution_of_turn_openings`) and the continuous leg
  (`soniox_live_session`). Unset runs Soniox as an own-key session does, with
  endpoint detection off; `managed` is the policy managed sessions receive;
  `aggressive` is a faster setting (level 3, sensitivity 0.6, at most 500 ms).
- `LUMEN_LIVE_ELEVENLABS_VAD_SILENCE_SECS=<seconds>` on the ElevenLabs meeting
  leg replaces the shipped 0.8 s pause for one run.
- `LUMEN_LIVE_TEXT_OUT=<path>` writes each row's words, span, arrival
  (`created_at`) and last naming time (`speaker_updated_at`); the continuous
  Soniox leg also writes `<path>.start`, the wall clock when audio started, so
  arrival and naming can be measured against the end of each row's words.
  The meeting legs' `*-meeting-evidence.json` carries the same arrival times as
  `elapsed_ms` and can be replayed through the live row attributor.

Measured this way on 2026-09-30 (AMI slice, one to two runs each): from the end
of a line's words to its name, own-key Soniox 7.1 s median, managed Soniox
2.7 s, ElevenLabs 16 s at its old 1.5 s pause and 8–9 s at 0.8 s. These count
only lines that got a name: with managed Soniox about 30% of lines, mostly other
people's one-word replies stamped 60 ms, never did. On one 32 s continuous
recording, managed Soniox held a speaker's words until they paused, so a
monologue's first words waited about 8.6 s for their name.

ElevenLabs finishes a line after 0.8 s of silence (`vad_silence_threshold_secs`)
and has no vendor realtime diarization, so near-continuous fixtures need a
separate naturally paused leg; do not turn a row-count limitation into a false
speaker verdict.

#### Condition legs (nine paid sessions)

```bash
cargo test --config 'env.LUMEN_LIVE_VENDOR_LEGS="1"' \
  --manifest-path apps/desktop/src-tauri/Cargo.toml --bins \
  transcription::live_vendor_conditions -- --ignored --nocapture --test-threads=1
```

`--test-threads=1` is not optional: three parallel sessions against one vendor
can draw a 429 that the reconnect path swallows, and the leg then reads as a
success that measured nothing. Nine 30-second sessions take roughly five
minutes wall clock.

Every leg first proves three things, because every gate below is an *absence*
and an absence only says something about the product when whatever would have
filled it was working:

1. **It reached the vendor** — `sent_audio_ms > 0` and at least half the audio it
   fed, because "no speaker was invented" is trivially true of a session that
   spent 30 s in reconnect backoff. On the Soniox legs this is strengthened to
   `uplink_wire_audio_ms`, the accepted-bytes clock; the other two vendor paths
   do not record one, so there the number is audio *taken from the ring*, never
   audio proven delivered.
2. **The acoustic engine was alive** — `embedder_loaded`. Without the ONNX model
   the embedding worker exits at startup and every speaker number is zero on any
   input, which passes every gate below while measuring nothing.
3. **The pipeline settled** — `acoustic_settled`. An unsettled drain leaves every
   number a lower bound, and each gate below passes more easily on one.

A leg that fails any of the three is red, not a soft warning: the run cost money
and its numbers would otherwise read as evidence. After that:

| Leg | Audio | Gate | Measurement only |
| --- | --- | --- | --- |
| Near-silence (×3) | Low-level dither, ~−49 dBFS — deliberately **above** the −55 dBFS embedder floor, or the gate could not observe the engine at all | `engine_speakers == 0`: no participant may be born from an empty room | rows, characters |
| Clipped gain (×3) | Fixture ×12 into the rails, ~−7.6 dBFS | `durable_speakers <= 4`: bad gain must not manufacture participants | transcript quality |
| Quiet gain (×3) | Fixture at 2%, ~−60.4 dBFS | none in practice — see below | everything |

The quiet legs sit below the −55 dBFS silence gate in the speaker embedder, so
no embedding is produced and the roster is empty whatever the vendor returned.
Their `durable_speakers=0/4` is therefore a **measurement**, not a passing gate:
report it as "no speaker was identified at all", never as "the roster gate
held". The clipped legs are where that gate is genuinely exercised, on all three
vendors.

A near-silence Soniox leg legitimately reports `no transcript lines were
produced for … (completion state: …)` — the audio arrived and the vendor
honestly returned no words. Any other `[live-error …]` line, including the
variant saying audio "could not be delivered", fails the leg.

These tests spend vendor money. Run only the selected short fixture matrix and
record repetitions/cost boundaries. Do not run either file's legs to "check
something quickly".

### 5. Browser design-QA lane

#### Personal setup, providers and backup (LUM-0345)

Use the personal launcher (`pnpm desktop:personal frontend --port 1437`) for
browser design QA, on a free port. This lane uses synthetic bridge data and
proves UI behavior, not a native recording or an actual cloud upload. Personal
launchers and native personal builds reject managed replay/data-root environment
variables before opening a library; use the existing isolated managed replay
command for that lane.

- First run: Welcome → Your transcription provider → Ready. Select each live
  provider and verify its own optional password field; recording-only setup
  must finish without a trial claim or account. Returning users keep settings.
- Personal installs: the sidebar shows Personal workspace and opens Storage & backup.
  General has no account-plan upsell. A configured managed account retains its
  account controls; even a speech BYOK entitlement must not expose personal AI
  selection while calls route through the managed service.
- Settings → AI & summaries: select each API provider and Claude Code; verify
  only relevant fields, masked keys, explicit CLI sharing consent and actionable
  missing configuration. The Claude Code setup copy names `claude auth status`
  and `claude auth login` and distinguishes the CLI from Claude Desktop sign-in.
  Before meeting text is sent, sign-in and privacy controls are checked.
  With synthetic CLI fixtures, verify signed-out status yields `AI_CLI_SIGN_IN`
  with the login command, while malformed or inconsistent status responses yield
  `AI_CLI_STATUS` with the status command and update guidance. Transport failures
  such as timeouts, output limits or failure to start retain their specific errors. Both must stop before inference;
  neither error may expose raw CLI output or account details. For a real status
  check, use the executable selected in Lumen and record only the sign-in result,
  never raw output. The owner completes any login. A successful status check is
  not evidence of model access, quota or recap success. Installed CLI policy hooks
  may still process input; do not describe this as a complete filesystem or
  organization-policy sandbox.
- Settings → Storage & backup → Personal backup: check independent Local backup
  and Cloud-client folder controls. New destinations, automation and audio start off;
  text starts selected and the new-destination cap is 5 GiB. Folder changes reset
  consent/automation. Save is required before running. Verify each content choice,
  explicit readable-export consent, audio space warning, disabled/no-selection state,
  invalid limit, save, local success, partial audio, paused cap/full disk and retry.
  A cloud-client local write must never say the remote upload is verified.
- Refresh Storage usage; verify complete/incomplete/unavailable measurements and the
  overlap warning. Review older copies must preserve content not covered by newer
  revisions and must not imply original recordings were removed. With synthetic
  owned revisions, check unselected defaults, expired/incomplete review, explicit
  irreversible confirmation, separate cloud-deletion acknowledgment, Cancel review,
  safe complete/partial results and preview invalidation. Partial or failed cleanup
  must direct users to Open folder and inspect Cleanup pending folders; a new review
  cannot recover those leftovers. Verify Windows review-only behavior separately.
  Use synthetic files only. Check restore preview and confirmation for both schema 1 and schema 2.
  Never use the normal app data root or a real cloud folder for tests.
- Export → Assistant handoff — ChatGPT / Codex / Claude: the native save dialog
  produces a reviewable file. Export alone must not invoke an assistant or send
  the meeting to a provider.
- Check daybreak and midnight at narrow and wide widths, keyboard focus,
  disabled/loading/error/empty states. A valid backup restore needs separate
  synthetic native/core evidence; a mocked preview is not evidence of recovery.


Run the real desktop React frontend without native Tauri:

```bash
cd apps/desktop
pnpm exec vite --port 1420 --strictPort
```

Open `http://localhost:1420`. The dev-only bridge installs only when Tauri is
absent. Select **Start recording** or, from the browser console, use:

```javascript
__lumenLiveSim.start()
__lumenLiveSim.heal()
__lumenLiveSim.stop()
```

The simulator uses synthetic content and 12 synthetic speaker IDs. Use it for:

- Pulse/main live caption layout and no-reflow observation;
- responsive widths and 200% zoom;
- keyboard/focus and accessibility-tree checks;
- partial-to-final rendering, speaker heal, scroll-follow, and empty/error UI;
- daybreak and dark-theme screenshots.

#### Attributed speech reading and precise correction

Check a known speaker whose sentence arrives in several final chunks. The
shared paragraph renderer must show continuous sentence text under one speaker
heading, without repeated name/time chips. On a line built from two or more
source slices, **Correct a part** reveals those slices for precise speaker
correction. A line of one slice does not offer it: its speaker control already
changes the whole line (LUM-0302). Selecting a slice must
target its own time interval and speaker, including after several sources have
become one reading line. Different acoustic IDs, unknown words and mixed speech
remain boundaries; a shared display name or profile does not prove one voice.
Check both themes, keyboard focus, expansion and a late ownership change.
These browser checks do not establish acoustic or native capture accuracy.

#### Where the replay credentials actually live

Same file the top of this runbook names: **`.env.replay.local`** at the repository root — mode 0600
and gitignored, exactly as §II.4 prescribes. Source it rather than passing values on a command line:

```bash
set -a && . ./.env.replay.local && set +a
export LUMEN_DEV_LIVE_TEST_USER_ID="$LUMEN_TEST_API_USER_ID"   # the API side wants the same uuid
```

Named here because a whole session was spent reporting the native lane as "blocked on credentials"
after checking `.env.local` and `.env.test` and never trying this filename. `LUMEN_TEST_API_TOKEN`
is also not a secret — §II.4 already says `tok-live-test` is the repository's fixed non-production
bearer.

Also: `pnpm dev:cloud` must be running first, and it needs the `LUMEN_DEV_LIVE_TEST_USER_ID`
mapping in its own environment or the replay bearer resolves to nobody.

#### Surfaces added 2026-08-28 — check these too

New surfaces an operator would not think to look for, which is exactly the gap
this section exists to close:

- **Meetings toolbar — Folder and Tag filters** (LUM-0258). Both *hide
  themselves when nothing exists to filter by*, so an empty library makes them
  invisible rather than broken-looking. The dev bridge seeds two folders and two
  tags so the lane can reach them at all; without that seed this surface cannot
  be tested here. Check they wrap rather than overflow at tablet width — the row
  now carries five selects.
- **Session detail — folder picker and tag chips** (LUM-0258), on the meeting
  header's facts line (every tab). Typing a name and pressing Add creates the
  tag if it is new.
- **Session detail — compact layout** (LUM-0302). The header is two rows: back
  arrow, title and Rename; then date, length, language, speaker avatars,
  folder, tag and **Move to Trash** (an icon at the end of the line, named for
  screen readers, with its confirmation dialog). Each tab has one toolbar row:
  Recap — template, **Tune**, **Generate new version**, **Timestamps**, **Copy
  all**; Transcript — the speaker chips (one row that scrolls sideways),
  **Insights** (a popover; Escape or a click elsewhere closes it) and the line
  count; Audio Playback — Play, previous/next line (icons), −10s/+10s, the
  time, volume, speed, **Transcript** (show/hide) and **Export audio**, with the
  seek bar under them. At 960×640 the Transcript tab shows at least six lines
  and the Recap tab its first section; a regression looks like the old stacked
  rows pushing the content below the fold.
- **Audio Playback — volume slider and mute** (LUM-0255), left of the speed
  picker. The icon distinguishes muted from turned-all-the-way-down.
- **AI Assistant is a rail, not a takeover** (LUM-0254). With it open the tab
  content must remain visible and tab clicks must still switch tabs. Both were
  broken before; a regression here looks exactly like the old behaviour.

**Harness note.** A synthetic `Return` keypress does *not* trigger native
implicit form submission in the browser pane. The tag input submits correctly
via its Add button and via `form.requestSubmit()`; if Enter appears not to work
here, verify with `requestSubmit()` before filing it as a defect. This was
nearly reported as a bug that did not exist.

Browser panes can report the page as hidden, which throttles timers and causes
the app to skip hidden-page polling. Record visibility state before measuring
cadence. If a test overrides it to `visible`, disclose that intervention; the
result is design-QA evidence, not native timing.

### 6. Minimum all-vendor matrix

Run the same fixture version, reference boundary, route type, and repetitions
for Speechmatics, Soniox, ElevenLabs, AssemblyAI, and Meta Muse where the
provider supports the requested language and capability:

1. clean exact English;
2. mild echo/noise;
3. severe low-SNR/echo/dropout;
4. Bengali explicit language and auto language;
5. natural multi-speaker meeting with overlap;
6. naturally paused speech for VAD-commit providers;
7. silence and near-silence;
8. clipped/very quiet/very loud input;
9. Stop during backlog and immediately after fixture end;
10. disconnect/reconnect, token refresh, and unavailable vendor;
11. long-session bounded-memory/latency stability;
12. mic-only, system-only, and mixed-source paths where platform acceptance is
    required.

Repeat managed direct, managed relay, and BYOK direct where implemented. A
result may say “all realtime vendors” only after all five vendors ran the same
fixture/scorer boundary. Report unsupported languages and missing credentials
explicitly. The legacy three-vendor probe and native harness below do not include
AssemblyAI or Muse; their relay legs require separate evidence.

---

## Part V — Logs, evidence, cleanup, and troubleshooting

### 1. Desktop logs and diagnostics

In the desktop, open **Settings → Help → Diagnostics**.

- **Copy diagnostic report** includes app version, platform/architecture,
  bundle ID, resolved log directory, speaker model/gate presence, and recent UI
  errors. Review and redact it before attaching anywhere.
- **Open log folder** reveals the OS-resolved directory. Inspect `lumen.log`
  and rotated `lumen.*.log`; do not guess the path because dev and packaged
  builds can differ.
- Capture only the lines around the opaque test run and stable error code.
  Remove tokens, URLs with query secrets, user/session identifiers, transcript
  text, private paths, and vendor response bodies before publication.

For a dev build, also observe the terminal that started the app. Do not use a
different process's terminal as a test-control surface.

### 2. Dashboard/API observations

- **API logs:** filter by provider and operation; retain status, duration,
  typed error/degradation, and opaque run label. Do not retain headers or full
  request/response payloads.
- **Vendor ops:** verify the expected processor received usage and completion.
- **Audit log:** verify route changes, bonus grants, BYOK changes, and repairs.
- **Network panel:** record method, path template, status, request ID, and stable
  error code. Redact exact account/session IDs.
- **Console:** record reproducible page errors and accessibility warnings. A
  clean console is supporting evidence, not proof of correctness.

### 3. Result record

Use this template for each leg:

```markdown
## <opaque run label>

- Commit/build:
- Date/time and platform:
- Lane: native interactive | browser design QA | headless native core | direct probe
- Fixture ID/version/SHA-256:
- Reference boundary and scorer version:
- Vendor and capability:
- Route: managed-direct | managed-relay | BYOK-direct
- Routing policy version:
- Account state: trial/subscribed, active, managed/BYOK (no identifier)
- Mic/system-audio/mute/language settings:
- Repetition:
- Expected:
- Visible observations:
- First audio / partial / stable final / completion timing:
- WER/CER and partial rewrite/retraction metrics:
- Expected/visible/persisted speakers; unknown/confused share; DER/B3-F1:
- Correction and permitted-learning outcome:
- Recap decision/action/owner/evidence results:
- Assistant answer/abstention/citation results:
- Stop/reconnect/degradation result:
- Scrubbed log/request IDs:
- Pass/fail and exact acceptance criterion:
- Coverage gaps:
```

Never put application meeting IDs, account identifiers, owner-local paths, or
verbatim private content in the record.

### 4. Prior procedures actually exercised

This section is historical context, not a current acceptance claim.

- A native macOS debug bundle has been exercised with the guarded
  `LUMEN_TEST_AUDIO_FILE` source, system audio disabled, dashboard-controlled
  managed routing, normal Start/Stop, Pulse observation, persisted transcript,
  recap, evidence navigation, and Assistant interaction.
- Speechmatics and Soniox have historical native labelled replay evidence, but
  sanitized legacy reports are not release proof for the current build.
- On 2026-07-31 the headless native core ran all three realtime vendors through
  the production streamer and speaker engine using the four-reader registered
  fixture. That proves the below-button pipeline at that commit, not native
  pointer navigation.
- On 2026-07-31 the real desktop React UI was operated in the browser design-QA
  lane. It exercised Live, Meetings, session detail, Recap, speaker chips,
  Pulse captions, synthetic speaker healing, narrow width, 200% zoom, and
  accessibility-name checks. It did not operate a native macOS WebView.
- Direct same-audio protocol probes have run Speechmatics, Soniox, and
  ElevenLabs, including Bengali and adverse mutations. Those results remain
  direct-protocol evidence only.

Always rerun the ticket's required matrix at the candidate commit. Do not
inherit “passed” from this history.

### 5. Cleanup

1. Stop the recording through **Stop recording** and wait for terminal state.
2. Restore the authorized original dashboard route and read the version/chain
   back.
3. Return BYOK permission and desktop mode to their authorized starting state.
4. Confirm no active test session remains in dashboard **Users**.
5. Quit only the desktop instance and cloud stack that you started.
6. Review the disposable replay root for required scrubbed metrics. Then remove
   it only when the run explicitly authorizes deletion and durable evidence is
   already stored. Never delete the normal Lumen data root.
7. Clear temporary screenshots/log excerpts that contain identifiers after the
   scrubbed report is durable.
8. Check `git status`; test output must not have modified source, settings,
   governance files, or fixture truth unexpectedly.
9. Update the owning ticket, GitHub issue, and Project item with exact commands,
   results, failures, and remaining gaps. A skipped vendor remains open.

### 6. Common failures

| Symptom | Check | Correct response |
| --- | --- | --- |
| Dashboard cannot reach API | Printed API URL, API terminal, dashboard environment | Reuse/start the intended stack; do not change auth to mask outage |
| PostgreSQL UUID/foreign-key error | Replay mapping names an existing UUID-backed test user | Fix supported test-account mapping; do not use `pro_user` |
| No managed captions | Signed-in state, refreshed entitlement, bonus/plan, live route, vendor credential | Repair the failed supported prerequisite; do not bypass entitlement |
| Pulse shows wrong vendor | New recording started after policy readback? managed vs BYOK? | Stop safely, correct mode/route, start a new isolated leg |
| System audio silently absent | Screen & System Audio Recording permission, app restart, toggle state | Grant normally and relaunch; preserve explicit failure |
| Fixture creates no mic signal | Replay guards, WAV PCM format/path, fresh debug build | Fix harness input; do not switch to private audio |
| Every row is unknown | Did acoustic embedding worker/model start? Is this browser mock identity data? | Validate production wiring/fixture before filing product defect |
| ElevenLabs has no final on continuous speech | VAD-commit behavior and fixture pauses | Run naturally paused fixture; report unknown settle time |
| Stop hangs | Capture UI, streamer/backlog logs, vendor completion | Preserve evidence; use bounded failure procedure, not force-quit first |
| Browser timing stalls | `document.visibilityState`, hidden-page polling | Disclose/repair harness; do not call it native latency |
| Speaker count looks perfect but one person is missing | Confusion/ownership, not only unknown-row count | Score against truth; zero unknowns can still hide a merged participant |
| Recap/Assistant is cited but wrong | Open exact evidence span and compare predicate/value/modality | Fail groundedness; citation syntax alone is not evidence |

## Source map

Use these paths to check the procedure when the app changes:

- Cloud launcher: `scripts/dev-cloud.sh`
- Dashboard auth/routes: `apps/dashboard/src/lib/auth.tsx`,
  `apps/dashboard/src/App.tsx`
- Bonus usage UI: `apps/dashboard/src/pages/UsersPage.tsx`
- Vendor routing UI: `apps/dashboard/src/pages/VendorRoutingPage.tsx`
- Live rate creation: `apps/dashboard/src/pages/RateCardsPage.tsx`,
  `apps/dashboard/src/components/config/CreateLiveRateCardModal.tsx`
- Desktop routes/sidebar: `apps/desktop/src/App.tsx`,
  `apps/desktop/src/components/Sidebar.tsx`
- Main-window live captions: `apps/desktop/src/components/HomeLiveCaptions.tsx`
- Recording setup: `apps/desktop/src/components/RecordingInputControls.tsx`
- Pulse controls: `apps/desktop/src/windows/Pulse.tsx`
- Session tabs: `apps/desktop/src/pages/SessionDetail.tsx`
- Speaker correction: `apps/desktop/src/components/SpeakerQuickPicker.tsx`
- Recap and Assistant: `apps/desktop/src/components/SessionRecapTab.tsx`,
  `apps/desktop/src/components/SessionAssistant.tsx`
- Debug replay guards: `apps/desktop/src-tauri/src/runtime_paths.rs`,
  `apps/desktop/src-tauri/src/audio/mod.rs`
- System audio permissions: `apps/desktop/src-tauri/src/audio/system.rs`
- Native all-vendor core: `apps/desktop/src-tauri/src/transcription/live_vendor_session.rs`,
  `apps/desktop/src-tauri/src/transcription/live_vendor_conditions.rs`
- Browser simulator: `apps/desktop/src/lib/devBrowserMock.ts`
- Diagnostics: `apps/desktop/src/components/HelpDiagnosticsPanel.tsx`
- Fixture registry:
  `docs/project/testing/labelled-audio-fixture-registry.md`
- Owning harness ticket:
  `docs/project/tickets/desktop-quality/LUM-0088-live-session-test-harness.md`

When a label, route, replay guard, or permission behavior changes, update this
runbook in the same change. Do not leave operators following a remembered UI.


### Personal setup and Help (LUM-0348)

`pnpm start` and `pnpm dev` now select the personal desktop launcher. They are
ordinary user startup commands, not isolated QA commands. Do not launch them
against the normal library for testing. `pnpm run doctor` checks tools without
opening that library. Browser design QA still uses `pnpm desktop:personal frontend`.
Its dev-only account mock now follows the build mode, so personal preview does not
show configured managed sign-in. For managed sign-in design QA, use
`LUMEN_MANAGED_RELEASE=1 pnpm --filter @lumen/desktop dev:frontend` in a separate
preview. Both remain synthetic browser previews, not authentication tests.

Settings → Help starts with an offline Getting started guide, followed by the
existing diagnostics. Check recording-only guidance, AI billing/context guidance,
and Storage & backup limits. Follow each settings link and verify its tab opens.
Check keyboard focus, hover and wrapping in daybreak and a dark theme. These
browser checks do not prove native permissions, provider access or persistence.

AI chat is now a sidebar destination (`/chat`). Verify its default context is
No meetings, and that opening the view performs no meeting query or inference.
Choose a recording explicitly to include it; after sending, context stays locked
until New chat. Leaving the view clears the ephemeral conversation. Check the
connection/model/requested effort summary near both chat composers, the Settings
link, missing-key state, Stop response and late-result discard. In Settings → AI
& summaries, verify suggested/manual model entry, Provider default, invalid saved
effort and refresh error states. Synthetic browser mocks are not live model access.

Personal native acceptance remains unverified: the normal library, keychain,
avatars and logs are not isolated by a data-directory override alone. Do not add
or use a partial personal QA root or spoof HOME. This run uses browser design QA
and synthetic native unit tests; an actual personal launch needs a separately
reviewed whole-process isolation design.

For standalone AI chat, verify that the context card becomes compact after the
first turn and the newest reply is visible when already following the bottom.
Scroll up before a second reply arrives: the reader's position must remain fixed,
with a keyboard-accessible Jump to latest reply action. Retest at1280×720 in
daybreak and midnight.


### Recording-only and error recovery (LUM-0351)

Use the browser design-QA lane with synthetic rejected IPC for UI checks. A
missing selected live-transcription key is a caption setup notice, not a failed
recording: recording stays active, the message names Soniox, ElevenLabs or
Speechmatics as selected, and directs setup to Settings → Transcription before
the next recording. Pulse says **Live captions off**. A late-opened window must
recover the same notice from `get_live_captions_block`. No plan-upgrade or managed
sign-in instruction belongs to a missing personal key.

Check a rejected Stop, including Pulse-open failure followed by rejected rollback.
If native capture is active or unknown, keep the recording state and retryable
controls. The main sidebar offers **Stop recording** during this failure. If a
`recording-stopped` event arrives while the state query is pending, a late failed
query must not resurrect the recording. Headless state tests cover these races;
browser simulation does not prove microphone capture or file persistence.

For shared errors, check the named action, recovery guidance, code and reference.
**Details** expands a selectable safe report; **Copy details** confirms success or
shows manual-copy guidance on clipboard denial. The same reference must appear
in the bounded diagnostic buffer and log write. Test Tab/Shift+Tab trapping,
Escape, focus restoration, narrow/short windows, and daybreak plus midnight. The
panel scrolls within the viewport when expanded. Do not add raw paths, keys,
request arguments or meeting text to a report to make a failure more specific.

Check Settings boot, Meetings, Home recent sessions, Trash and session details
with initial/refresh read failures: show Retry and retain loaded rows where
applicable, never claim an empty library or missing recording on read failure.
Check export cancellation versus rejected dialog, backup/restore failures,
calendar saved-but-verification-failed, vocabulary saved-but-refresh-failed,
recap and chat errors. Partial success must retry only the failed read. Error
boundaries use the same stable report rather than exposing thrown text.
Settings → Help documents error reporting; copied diagnostics omit both local
log-path fields. These checks use synthetic data, with no credentials, uploads,
paid inference, normal-library writes or owner-process restart.


### Personal ChatGPT plan connection (LUM-0350)

In browser design QA, Settings → AI & summaries → Personal AI now offers
**ChatGPT plan · own sign-in** separately from OpenAI API keys and installed
Claude Code. Check disconnected, pending, connected, missing plan permission,
protected-store unavailable and safe error states in daybreak and midnight.
The dev-only bridge supports `?tab=recap&planPreview=connected`, `permission`,
`unavailable`, `pending` and `error` on the Settings route. Select the ChatGPT
provider after loading a scenario. These states contain synthetic accounts and
make no account or inference request.

Check **Continue with ChatGPT**, **Cancel sign-in**, **Add another account**,
**ChatGPT account**, **Sign out**, **Refresh account models**, the plan model
picker and effort picker. A saved model remains visibly unverified until refreshed;
unknown models have only Provider default, and Ultra must not be invented.
Refresh and send are disabled when the connection is incomplete. Focus, hover,
loading/disabled controls and safe Details must remain readable. Help documents
setup and distinguishes recap omission notices from connection failures.

Synthetic native tests cover OAuth/JWT, callback bounds, protected publication,
refresh/account races and completed-stream handling. Browser mocks cannot prove
real sign-in, permission prompts, native IPC or account access. Real OAuth is an
owner action: never enter credentials, extract another app's tokens, accept new
permissions, or send meeting content as a QA shortcut. Preserve the personal
native isolation boundary above. Sign-out cannot claim successful server
revocation when the network failed; local cleanup failures must be visible.

### Towline connection and reviewed action transfer (LUM-0357)

Use a disposable Lumen data root and synthetic meeting. A production Towline token is entered only by the owner. For protocol tests, use an isolated Towline account/API and synthetic credential store; never point a fixture at a real account.

1. In Towline, open Account → Connect Lumen. Read the token permission explanation, create a named token and save it once in Lumen → Automations → Towline. Check HTTPS server/app origins before connecting. The first connection verifies account/scope and native credential write/readback. A locked or unsupported store must remain disconnected or unavailable.
2. Open a synthetic meeting's Recap, choose Send to Towline, select specific actions and review each outgoing title, optional notes and date. Only reviewed fields and an opaque source reference leave Lumen. Send to personal Inbox; no inferred assignee/date or transcript attachment.
3. Verify one task appears on two open Towline clients. Retry the same transfer after an interrupted response; task count stays one. Change reviewed payload under the same source identity and verify conflict rather than silent overwrite.
4. Complete the task in Towline; refresh its receipt in Lumen and verify Completed with a checked time. Offline/expired token must say Unavailable; deleted task must say Missing and never silently reappear.
5. Use Open in Lumen from the task. Warm and cold navigation must open the exact synthetic meeting; optional timestamp opens its transcript at that point. Invalid/expanded URI refuses navigation. Missing/local-only source must not open a different meeting.
6. Close and reopen the isolated app; verify the protected connection and durable receipt survive. Disconnect removes only the connector credential, keeps history, and reports native deletion failure honestly. Switching Lumen account or Towline destination must never retarget a pending transfer.
7. Repeat keyboard navigation and main states in daybreak and one dark theme. Name native vs browser lanes separately. Linux currently has no protected connector backend; do not call it connected or claim native coverage without a supported store.

In Automations → Towline, the server defaults to `https://towline.nim23.com`.
Leave **Towline app origin (optional)** empty when the web app uses the same
origin. **Connect Towline** clears the password after success. A failed setup
can show **Unavailable** and **Disconnect Towline** so a partially created native
entry can be removed explicitly. **Check connection** verifies the existing
entry; it does not silently replace it. Linux has no protected backend yet.

In Recap, **Send to Towline** snapshots the currently edited Actions section,
even before the editor's save debounce completes. Every **Include action** box
starts unchecked. Review **Task title**, **Notes (optional)** and **Due date
(optional)**, then choose **Send selected to Inbox**. **Close review** returns
focus to the trigger. Editing the recap while a review is open does not change
that review's payload; close and reopen it to read the latest actions.

**Transfer history** shows the original server/account, saved fields, status and
last checked time. **Retry saved transfer** reuses those saved fields; it never
submits current draft edits. **Refresh status** appears only for a linked task.
Old destinations stay visible, but require reconnecting the original account
before retry/refresh. **Open in Towline** opens that receipt's saved HTTPS app
origin. Check offline/error/loading/disabled and keyboard focus states in both
daybreak and midnight. React tests with a mocked bridge prove UI behavior only,
not native keychain persistence or actual HTTPS delivery.

Source links use the official Tauri deep-link/single-instance plugins. Never register a test app over the owner's installed protocol handler or launch the owner's app with synthetic/private fixtures; use the runbook's isolated app identity and explicit target path. Native OS coverage is per platform.

For end-user setup and the guest/cloud ownership boundary, see
[Towline integration](towline-integration.md). The implementation does not adopt
a signed-out connection or its receipts when first sign-in assigns meetings to
a cloud owner. Test owner isolation without relaxing it to recover old history.
Before account deletion, disconnect the connector or revoke its token in Towline;
account deletion does not imply connector-secret cleanup.

Exercise destination replacement after the UI's preflight but before native
send, retry and refresh. The required expected origin/account must be checked
under the existing owner lock before creating an outbox row, selecting a saved
receipt or issuing HTTP. Include the same action key at two destinations; the
old receipt must never select the new destination's row.

Exercise actual single-meeting permanent deletion and batch Empty Trash, whose
shared deletion transaction temporarily disables foreign-key cascades. Verify
all local transfer payloads for deleted meetings are removed, including old
owners/destinations, while unrelated meetings and remote Towline tasks remain.
Soft Trash must retain restorable history.

Validation checkpoint: the final local canonical gate, focused tests, both-theme
browser checks and disposable macOS credential probe are recorded in
`reports/agent-runs/20261104-towline-integration/final-verification-summary.md`.
Installed cold/warm `lumen` protocol launches, installed credential identity and
Windows runtime remain unverified. Do not replace those lanes with a mocked
bridge or overwrite the owner's protocol registration.
