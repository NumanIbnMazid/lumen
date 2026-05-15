#!/usr/bin/env python3
"""
Apply Turso / libSQL DDL from docs/sql using credentials in .env (same keys as the desktop app).

Reads (in order, matching apps/desktop/src-tauri/src/main.rs):
  1. <repo>/.env — does not override variables already set in the process environment
  2. <repo>/apps/desktop/.env — overrides
  3. <repo>/apps/desktop/src-tauri/.env — overrides

Uses LUMEN_CLOUD_SYNC_URL + LUMEN_CLOUD_SYNC_AUTH_TOKEN and the Turso HTTP pipeline API
(Hrana over HTTPS), so no interactive `turso auth login` is required.

If HTTPS fails with SSL verify errors on macOS (python.org Python), install `certifi`
(`pip install certifi`) or set `SSL_CERT_FILE` to a CA bundle path.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import ssl
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
DOCS_SQL = REPO_ROOT / "docs" / "sql"
ENV_CHAIN: list[tuple[Path, bool]] = [
    (REPO_ROOT / ".env", False),
    (REPO_ROOT / "apps" / "desktop" / ".env", True),
    (REPO_ROOT / "apps" / "desktop" / "src-tauri" / ".env", True),
]

SCHEMA_VERSION_DDL = """
CREATE TABLE IF NOT EXISTS _schema_version (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL,
    filename TEXT NOT NULL
);
"""

CONFIRM_FLUSH = "I_UNDERSTAND_FLUSH_REPLICATED_TABLES"
CONFIRM_CLEANUP = "I_UNDERSTAND_DROP_LEGACY_TRANSCRIPT_TABLES"


def load_dotenv_files() -> None:
    """Populate os.environ from the same .env chain as the Tauri app."""

    for path, override in ENV_CHAIN:
        if not path.is_file():
            continue
        for raw_line in path.read_text(encoding="utf-8").splitlines():
            line = raw_line.strip()
            if not line or line.startswith("#"):
                continue
            if line.startswith("export "):
                line = line[7:].strip()
            if "=" not in line:
                continue
            key, _, val = line.partition("=")
            key = key.strip()
            if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key):
                continue
            val = val.strip()
            if (val.startswith('"') and val.endswith('"')) or (val.startswith("'") and val.endswith("'")):
                val = val[1:-1]
            if not override and key in os.environ:
                continue
            os.environ[key] = val


def resolve_pipeline_url(lumen_cloud_sync_url: str) -> str:
    """
    LUMEN_CLOUD_SYNC_URL is typically libsql://db-org.turso.io
    Turso HTTP pipeline expects https://db-org.turso.io/v2/pipeline

    Override with full LUMEN_TURSO_PIPELINE_URL (…/v2/pipeline) when you only want the migrate script
    to hit Turso and keep LUMEN_CLOUD_SYNC_URL unset.
    """
    explicit = os.environ.get("LUMEN_TURSO_PIPELINE_URL", "").strip()
    if explicit:
        return explicit if explicit.endswith("/v2/pipeline") else explicit.rstrip("/") + "/v2/pipeline"
    u = lumen_cloud_sync_url.strip()
    if not u:
        raise ValueError(
            "set LUMEN_CLOUD_SYNC_URL or LUMEN_TURSO_PIPELINE_URL (full …/v2/pipeline) after loading .env"
        )
    if u.startswith("libsql://"):
        host = u[len("libsql://") :].split("/")[0]
        return f"https://{host}/v2/pipeline"
    if u.startswith("https://"):
        base = u.split("?", 1)[0].rstrip("/")
        if base.endswith("/v2/pipeline"):
            return base
        return base + "/v2/pipeline"
    raise ValueError(
        "LUMEN_CLOUD_SYNC_URL must start with libsql:// or https://, "
        "or set LUMEN_TURSO_PIPELINE_URL to the full …/v2/pipeline URL"
    )


def strip_full_line_comments(sql: str) -> str:
    out: list[str] = []
    for line in sql.splitlines():
        s = line.strip()
        if s.startswith("--"):
            continue
        out.append(line)
    return "\n".join(out)


def split_sql_statements(sql: str) -> list[str]:
    """
    Split on semicolons outside of '...' and "..." string literals.
    Good enough for shipped Turso DDL (no procedural bodies).
    """
    sql = strip_full_line_comments(sql)
    parts: list[str] = []
    buf: list[str] = []
    in_single = False
    in_double = False
    i = 0
    while i < len(sql):
        c = sql[i]
        if in_single:
            buf.append(c)
            if c == "'":
                if i + 1 < len(sql) and sql[i + 1] == "'":
                    buf.append(sql[i + 1])
                    i += 2
                    continue
                in_single = False
            i += 1
            continue
        if in_double:
            buf.append(c)
            if c == '"':
                if i + 1 < len(sql) and sql[i + 1] == '"':
                    buf.append(sql[i + 1])
                    i += 2
                    continue
                in_double = False
            i += 1
            continue
        if c == "'":
            in_single = True
            buf.append(c)
        elif c == '"':
            in_double = True
            buf.append(c)
        elif c == ";":
            stmt = "".join(buf).strip()
            if stmt:
                parts.append(stmt)
            buf = []
        else:
            buf.append(c)
        i += 1
    tail = "".join(buf).strip()
    if tail:
        parts.append(tail)
    return parts


def _https_context() -> ssl.SSLContext:
    """
    Prefer explicit CA bundle (SSL_CERT_FILE), then certifi, then common OS paths.
    Avoids SSL failures on Python.org macOS builds before Install Certificates is run.
    """
    ssl_cert = os.environ.get("SSL_CERT_FILE", "").strip()
    if ssl_cert and os.path.isfile(ssl_cert):
        return ssl.create_default_context(cafile=ssl_cert)
    try:
        import certifi

        return ssl.create_default_context(cafile=certifi.where())
    except ImportError:
        pass
    for path in (
        "/etc/ssl/cert.pem",
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/pki/tls/certs/ca-bundle.crt",
    ):
        if os.path.isfile(path):
            return ssl.create_default_context(cafile=path)
    return ssl.create_default_context()


def post_pipeline(url: str, token: str, statements: list[str], dry_run: bool) -> None:
    if dry_run:
        print(f"[dry-run] would POST {len(statements)} statement(s) to {url}")
        return
    # Batch to keep JSON bodies reasonable.
    batch_size = 40
    for start in range(0, len(statements), batch_size):
        chunk = statements[start : start + batch_size]
        requests: list[dict] = [{"type": "execute", "stmt": {"sql": s}} for s in chunk]
        requests.append({"type": "close"})
        body = json.dumps({"requests": requests}).encode("utf-8")
        req = urllib.request.Request(
            url,
            data=body,
            method="POST",
            headers={
                "Authorization": f"Bearer {token}",
                "Content-Type": "application/json",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=120, context=_https_context()) as resp:
                payload = json.loads(resp.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            detail = e.read().decode("utf-8", errors="replace")
            if token and token in detail:
                detail = detail.replace(token, "<token>")
            raise RuntimeError(f"HTTP {e.code}: {detail}") from e
        _raise_on_pipeline_errors(payload)


def _raise_on_pipeline_errors(payload: dict) -> None:
    results = payload.get("results")
    if not isinstance(results, list):
        raise RuntimeError(f"unexpected pipeline response: {payload!r}")
    for i, item in enumerate(results):
        t = item.get("type")
        if t == "error":
            raise RuntimeError(f"pipeline step {i}: {item!r}")
        if t != "ok":
            raise RuntimeError(f"pipeline step {i}: unexpected {item!r}")
        resp = item.get("response") or {}
        if resp.get("type") == "execute":
            result = resp.get("result") or {}
            err = result.get("error")
            if err:
                raise RuntimeError(f"execute error: {err}")


def destructive_confirmation_required(filename: str) -> str | None:
    n = filename.lower()
    if "flush" in n and n.endswith(".sql"):
        return CONFIRM_FLUSH
    if "cleanup" in n and n.endswith(".sql"):
        return CONFIRM_CLEANUP
    return None


def resolve_sql_path(path_str: str) -> Path:
    p = Path(path_str).expanduser()
    if p.is_file():
        return p.resolve()
    q = REPO_ROOT / path_str
    if q.is_file():
        return q.resolve()
    raise FileNotFoundError(path_str)


def migration_numeric_version(filename: str) -> int | None:
    m = re.search(r"turso-migration-(\d+)", filename, re.I)
    if not m:
        return None
    return int(m.group(1))


def summarize_statement_kinds(stmts: list[str], limit: int = 16) -> str:
    kinds: list[str] = []
    for s in stmts[:limit]:
        m = re.match(r"\s*(\w+)", s)
        kinds.append(m.group(1).upper() if m else "?")
    tail = " …" if len(stmts) > limit else ""
    return ", ".join(kinds) + tail


def ensure_schema_version_table(pipeline_url: str, token: str, dry_run: bool) -> None:
    stmts = split_sql_statements(SCHEMA_VERSION_DDL)
    post_pipeline(pipeline_url, token, stmts, dry_run=dry_run)


def record_applied_migration(
    pipeline_url: str, token: str, version: int, filename: str, dry_run: bool
) -> None:
    now_ms = int(time.time() * 1000)
    fn_esc = filename.replace("'", "''")
    sql = (
        f"INSERT INTO _schema_version (version, applied_at, filename) "
        f"VALUES ({version}, {now_ms}, '{fn_esc}') "
        f"ON CONFLICT(version) DO UPDATE SET applied_at = {now_ms}, filename = '{fn_esc}'"
    )
    post_pipeline(pipeline_url, token, [sql], dry_run=dry_run)


def fetch_remote_schema_versions_json(pipeline_url: str, token: str) -> dict:
    sql = "SELECT version, applied_at, filename FROM _schema_version ORDER BY version ASC"
    body = json.dumps(
        {"requests": [{"type": "execute", "stmt": {"sql": sql}}, {"type": "close"}]}
    ).encode("utf-8")
    req = urllib.request.Request(
        pipeline_url,
        data=body,
        method="POST",
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=120, context=_https_context()) as resp:
            payload = json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as e:
        detail = e.read().decode("utf-8", errors="replace")
        if token and token in detail:
            detail = detail.replace(token, "<token>")
        raise RuntimeError(f"HTTP {e.code}: {detail}") from e
    _raise_on_pipeline_errors(payload)
    return payload


def migration_files(include_baseline: bool) -> list[Path]:
    files: list[Path] = []
    if include_baseline:
        p = DOCS_SQL / "turso-baseline-schema.sql"
        if p.is_file():
            files.append(p)
    mig = sorted(
        DOCS_SQL.glob("turso-migration-*.sql"),
        key=lambda x: x.name,
    )
    files.extend(mig)
    return files


def run_file(
    path: Path,
    pipeline_url: str,
    token: str,
    dry_run: bool,
    *,
    record_migration_row: bool = True,
) -> None:
    text = path.read_text(encoding="utf-8")
    stmts = split_sql_statements(text)
    if not stmts:
        print(f"[skip] {path.name}: no executable statements after comment strip")
        return
    if dry_run:
        kinds = summarize_statement_kinds(stmts)
        print(f"[dry-run] {path.name}: {len(stmts)} statement(s) — {kinds}")
        return
    print(f"[apply] {path.name} ({len(stmts)} statement(s))")
    post_pipeline(pipeline_url, token, stmts, dry_run=False)
    ver = migration_numeric_version(path.name)
    if record_migration_row and ver is not None:
        record_applied_migration(pipeline_url, token, ver, path.name, dry_run=False)


def selftest() -> None:
    assert resolve_pipeline_url("libsql://a-b.turso.io") == "https://a-b.turso.io/v2/pipeline"
    os.environ["LUMEN_TURSO_PIPELINE_URL"] = "https://custom.example/v2/pipeline"
    assert resolve_pipeline_url("") == "https://custom.example/v2/pipeline"
    del os.environ["LUMEN_TURSO_PIPELINE_URL"]

    s = "SELECT ';';\nCREATE TABLE t (x TEXT);\n"
    assert len(split_sql_statements(s)) == 2
    s2 = "INSERT INTO t VALUES ('a''b');"
    assert split_sql_statements(s2) == ["INSERT INTO t VALUES ('a''b')"]
    assert destructive_confirmation_required("turso-flush-replicated-tables.sql") == CONFIRM_FLUSH
    assert destructive_confirmation_required("turso-cleanup-0015.sql") == CONFIRM_CLEANUP
    assert destructive_confirmation_required("turso-migration-0015-transcript-document.sql") is None
    assert migration_numeric_version("turso-migration-0016-user-preferences.sql") == 16
    print("selftest: ok")


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Apply Turso SQL migrations using .env credentials.",
        epilog=(
            f"Destructive files require an exact --require-confirmation flag: "
            f"flush → {CONFIRM_FLUSH}; cleanup → {CONFIRM_CLEANUP}."
        ),
    )
    parser.add_argument(
        "--baseline",
        action="store_true",
        help="Include docs/sql/turso-baseline-schema.sql before numbered turso-migration-*.sql",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Load .env and print what would run; no HTTP requests",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Query remote _schema_version and print rows (needs the same .env as apply).",
    )
    parser.add_argument(
        "--require-confirmation",
        metavar="SECRET",
        default=None,
        help="Exact acknowledgement string for destructive SQL (flush / cleanup files).",
    )
    parser.add_argument(
        "--selftest",
        action="store_true",
        help="Run built-in assertions and exit",
    )
    parser.add_argument(
        "sql_paths",
        nargs="*",
        help="Optional SQL file paths; if set, only these run (instead of the default migration set).",
    )
    args = parser.parse_args()
    if args.selftest:
        selftest()
        return 0

    load_dotenv_files()
    url_raw = os.environ.get("LUMEN_CLOUD_SYNC_URL", "").strip()
    token = os.environ.get("LUMEN_CLOUD_SYNC_AUTH_TOKEN", "").strip()
    pipeline_override = os.environ.get("LUMEN_TURSO_PIPELINE_URL", "").strip()
    if not token:
        print(
            "Missing LUMEN_CLOUD_SYNC_AUTH_TOKEN after loading .env.\n"
            "Create a DB token (e.g. `turso db tokens create <db>`) and set it in .env (see .env.example).",
            file=sys.stderr,
        )
        return 2
    if not url_raw and not pipeline_override:
        print(
            "Missing LUMEN_CLOUD_SYNC_URL (and no LUMEN_TURSO_PIPELINE_URL override).\n"
            "Set libsql://… from `turso db show <db> --url`, or set LUMEN_TURSO_PIPELINE_URL to the "
            "HTTPS pipeline URL (`turso db show <db> --http-url` + `/v2/pipeline`).",
            file=sys.stderr,
        )
        return 2
    try:
        pipeline_url = resolve_pipeline_url(url_raw)
    except ValueError as e:
        print(f"Invalid URL: {e}", file=sys.stderr)
        return 2

    if args.check:
        try:
            payload = fetch_remote_schema_versions_json(pipeline_url, token)
        except RuntimeError as e:
            print(str(e), file=sys.stderr)
            return 1
        print("_schema_version (remote):")
        printed = False
        for item in payload.get("results") or []:
            if item.get("type") != "ok":
                continue
            resp = item.get("response") or {}
            if resp.get("type") != "execute":
                continue
            res = resp.get("result") or {}
            rows = res.get("rows") or []
            cols = res.get("cols") or []
            names: list[str] = []
            for c in cols:
                if isinstance(c, dict) and c.get("name"):
                    names.append(str(c["name"]))
                elif isinstance(c, str):
                    names.append(c)
            if names:
                print("  " + " | ".join(names))
            for row in rows:
                if isinstance(row, list):
                    print("  " + " | ".join(str(x) for x in row))
                    printed = True
            break
        if not printed:
            print("  (no rows yet — apply migrations once)")
        return 0

    if args.sql_paths:
        try:
            files = [resolve_sql_path(p) for p in args.sql_paths]
        except FileNotFoundError as e:
            print(f"SQL file not found: {e}", file=sys.stderr)
            return 1
    else:
        files = migration_files(include_baseline=args.baseline)

    if not files:
        print(f"No SQL files to apply.", file=sys.stderr)
        return 1

    required: str | None = None
    for f in files:
        req = destructive_confirmation_required(f.name)
        if req:
            required = req
    if required and args.require_confirmation != required:
        print(
            f"Refusing destructive SQL without the correct acknowledgement.\n"
            f"Re-run with:  --require-confirmation {required}",
            file=sys.stderr,
        )
        return 2

    if not args.dry_run:
        ensure_schema_version_table(pipeline_url, token, dry_run=False)

    if args.dry_run:
        print(f"Pipeline URL: {pipeline_url}")
        print(f"Files ({len(files)}):")
        for f in files:
            print(f"  - {f}")
        for f in files:
            run_file(f, pipeline_url, token, dry_run=True, record_migration_row=False)
        return 0

    for f in files:
        run_file(f, pipeline_url, token, dry_run=False)
    print("Done.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
