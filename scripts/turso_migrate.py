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


def run_file(path: Path, pipeline_url: str, token: str, dry_run: bool) -> None:
    text = path.read_text(encoding="utf-8")
    stmts = split_sql_statements(text)
    if not stmts:
        print(f"[skip] {path.name}: no executable statements after comment strip")
        return
    print(f"[apply] {path.name} ({len(stmts)} statement(s))")
    post_pipeline(pipeline_url, token, stmts, dry_run=dry_run)


def selftest() -> None:
    assert resolve_pipeline_url("libsql://a-b.turso.io") == "https://a-b.turso.io/v2/pipeline"
    os.environ["LUMEN_TURSO_PIPELINE_URL"] = "https://custom.example/v2/pipeline"
    assert resolve_pipeline_url("") == "https://custom.example/v2/pipeline"
    del os.environ["LUMEN_TURSO_PIPELINE_URL"]

    s = "SELECT ';';\nCREATE TABLE t (x TEXT);\n"
    assert len(split_sql_statements(s)) == 2
    s2 = "INSERT INTO t VALUES ('a''b');"
    assert split_sql_statements(s2) == ["INSERT INTO t VALUES ('a''b')"]
    print("selftest: ok")


def main() -> int:
    parser = argparse.ArgumentParser(description="Apply Turso SQL migrations using .env credentials.")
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
        "--selftest",
        action="store_true",
        help="Run built-in assertions and exit",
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

    files = migration_files(include_baseline=args.baseline)
    if not files:
        print(f"No SQL files found under {DOCS_SQL}", file=sys.stderr)
        return 1

    if args.dry_run:
        print(f"Pipeline URL: {pipeline_url}")
        print(f"Files ({len(files)}):")
        for f in files:
            print(f"  - {f.relative_to(REPO_ROOT)}")
        for f in files:
            run_file(f, pipeline_url, token, dry_run=True)
        return 0

    for f in files:
        run_file(f, pipeline_url, token, dry_run=False)
    print("Done.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
