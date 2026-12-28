# LUM-0246 — Meetings pagination snaps back to page one

**Status:** Done
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-27
**Updated:** 2026-12-28
**Landed:** commit a6ac436a
**Issue:** #310
**Related:** LUM-0034

## What happens

On the Meetings page, pagination does nothing. Clicking a page number, `›` or `‹` leaves the reader
on page 1. The page-1 rows stay on screen, the page-1 button stays highlighted, and the app quietly
re-fetches page 1. With more than one page of meetings, everything past the first page is
unreachable.

## The mechanism, measured

The page clamped the reader's position to the page the **server last returned** instead of the page
the reader **asked for**:

```tsx
const safePage = Math.min(resolvedPage, totalPages);   // resolvedPage = last fetched page
useEffect(() => {
  if (!loading && page !== safePage) setPage(safePage);
}, [loading, page, safePage]);
```

`resolvedPage` cannot keep up with a click, because it only moves when a fetch lands. Tracing one
click on `›` from page 1:

1. `setPage(2)` — the reader's intent is now 2.
2. React re-renders. `useSessions` returns its current state, still `resolvedPage: 1`,
   `loading: false`. So `safePage` is 1.
3. Effects run in registration order. `useSessions`'s fetch effect goes first and calls
   `setLoading(true)`, but that is a *scheduled* update — the `loading` captured by the next
   effect's closure is still the `false` from this render.
4. The clamp effect therefore sees `!loading && 2 !== 1` and runs `setPage(1)`.

The click is undone roughly a millisecond after it happens, before its own fetch can return. Every
click loses the same race, which is why pagination looked completely dead rather than flaky.

### Why no test caught it

`SessionsList.pagination.test.tsx` mocks `useSessions` so the resolved page equals the requested
page **in the same render**:

```ts
useSessionsMock.mockImplementation((filter) => ({ page: filter.page ?? 1, loading: false, ... }));
```

That is the one thing a real fetch can never do. The mock closed the very gap the bug lives in, so
the test asserted `page: 2` was requested and passed, while the shipped page snapped back. The hook
itself was well covered and is not at fault — `useSessions.pagination.test.tsx` passes untouched.

## The fix

Clamp the requested page against the size of the library, not against the page last fetched:

```tsx
const safePage = Math.min(page, totalPages);
useEffect(() => {
  if (!loading && page > totalPages) setPage(totalPages);
}, [loading, page, totalPages]);
```

`totalPages` comes from `totalCount`, which the server updates together with `loading`, so the two
are always consistent when the clamp reads them. `resolvedPage` is no longer needed by the page and
is dropped from the destructure.

The clamp keeps its real job — pulling a reader back when their page stops existing — and the
narrower condition only fires when the requested page is genuinely past the end.

## Evidence

`apps/desktop/src/pages/SessionsList.pageNavigation.test.tsx` (new) drives the real `useSessions`
over a controllable `invoke`, so the server page trails the click exactly as in production.

Red-proofed both ways against the shipped code:

| test | before the fix | after |
| --- | --- | --- |
| moves to the next page and stays there | FAIL — requests page 1, renders page 1 | pass |
| walks forward across several pages without snapping back | FAIL — never leaves page 1 | pass |
| jumps straight to a numbered page | FAIL — never leaves page 1 | pass |
| goes back to the previous page | pass (vacuously — already stuck on page 1) | pass |
| pulls the reader back when their page no longer exists | n/a (new guard) | pass, and FAILS with the clamp removed |

Suite state, stated exactly. `cargo test` is 1438 passed / 0 failed. `pnpm ci:parity` — which runs
in a detached clean worktree, the way CI would — reports **Test (TS) passed, 2556 passed / 84
skipped**.

A `pnpm verify` in the owner's own working tree instead shows 16 failures, all in the speaker
capture-replay lane (`meetingCaptionQuality.test.ts`, `meetingRowTruth.test.ts`). Those tests read
`.qa-fixtures/`, which is gitignored, so they skip in a clean tree and only run where the owner's
paid captures sit on disk. They are unrelated to this change — failing before this commit and
unchanged by it. See LUM-0245 for what they measure and why the captures are stale.

## Scope checked, not assumed

`VoicesLibrary.tsx` paginates three lists, but slices arrays already in memory and clamps with
`Math.min(page, totalPages)` — the same shape as this fix, and correct there because nothing is
async. `SessionsList` is the only server-paginated list in the desktop app, so this defect had
exactly one site.

## Closed, 2026-12-28

The owner asked for finished issues to be reviewed and closed. The five page navigation tests pass in hosted CI. PR Checks run 52356613213 passed on the PR #596 tree, which is identical to commit ff01fb5d on `main`.
