# Useful Helpers

## App Runners

Generate env files and start api and dashboard:
pnpm dev:cloud
or
./scripts/dev-cloud.sh

Run the desktop app:
./scripts/start.sh

## Database

### Reset local SQLite (fresh library on this device)

Quit Lumen first.

./scripts/reset-local-db.sh              # backup + delete ~/.lumen/lumen.db
./scripts/reset-local-db.sh --full       # entire ~/.lumen (recordings too)

### Reset Turso cloud (flush + rebuild schema)

Uses `LUMEN_CLOUD_SYNC_URL` + `LUMEN_CLOUD_SYNC_AUTH_TOKEN` from `.env` (HTTP pipeline — no `turso auth login`):

./scripts/reset-cloud-db.sh --yes

Optional `LUMEN_TURSO_DB` only for `turso db shell` fallback when platform login is available.

### Regenerate remote schema manually (same DB name / URL)

cd /Users/numanibnmazid/Workspace/Personal/Projects/lumen

# Replace with your database name from `turso db list`
export LUMEN_TURSO_DB=lumenai

turso db shell "$LUMEN_TURSO_DB" < docs/sql/turso-flush-replicated-tables.sql
turso db shell "$LUMEN_TURSO_DB" < docs/sql/turso-baseline-schema.sql

### Nuclear option (new empty DB, new URL)

turso db destroy lumen-sync-dev   # name must exist; omit if first create
turso db create lumen-sync-dev
turso db show lumen-sync-dev --url   # put this in LUMEN_CLOUD_SYNC_URL
turso db tokens create lumen-sync-dev --expiration 90d   # optional: new LUMEN_CLOUD_SYNC_AUTH_TOKEN

turso db shell lumen-sync-dev < docs/sql/turso-baseline-schema.sql

## Pricing Notes

### Assembly AI

#### LLM Gateway
Model -> Input -> Output -> Model Code
GPT-5.2 -> $1.75 / 1M -> $14.00 / 1M -> gpt-5.2
GPT-5.1 -> $1.25 / 1M -> $10.00 / 1M -> gpt-5.1
GPT-5 Nano -> $0.05 / 1M -> $0.40 / 1M -> gpt-5-nano
Gemini 2.5 Flash Lite -> $0.10 / 1M -> $0.40 / 1M -> gemini-2.5-flash-lite

## Others

## codex fugu in full access mode

codex-fugu --sandbox danger-full-access --ask-for-approval never

### Windows ARM Dependencies

- Visual Studio Build Tools
- MSBuild Support for LLVM (clang-cl) toolset
- C++ Clang Compiler for Windows (20.1.8)
- MSVC Build Tools for ARM/ARM64EC (Latest)

### Github Workflow

- Run Github Workflow: gh workflow run release.yml --ref v0.1.0

### Test Passwords

- 786@Test12345

Card Details:

Card number - 4242 4242 4242 4242
Name on card - Test User
Expiry - 12/30
CVC - 100
Zip - 10001

## Claude Autopilot

./.claude/autopilot/autopilot.sh on       # arm it
./.claude/autopilot/autopilot.sh status   # armed? escalation? iterations used
./.claude/autopilot/autopilot.sh off      # stop, hand back to you
