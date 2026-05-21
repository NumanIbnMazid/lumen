#!/usr/bin/env python3
"""Execute SQL file(s) against Turso via HTTP /v2/pipeline (database token).

Uses LUMEN_CLOUD_SYNC_URL + LUMEN_CLOUD_SYNC_AUTH_TOKEN from the environment.
Optional LUMEN_TURSO_PIPELINE_URL override (from `turso db show DB --http-url` + /v2/pipeline).

No Turso CLI login required — same bearer the desktop app uses for libsql remote sync.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path


def pipeline_url_from_env() -> str:
    override = (os.environ.get("LUMEN_TURSO_PIPELINE_URL") or "").strip()
    if override:
        return override.rstrip("/")

    raw = (os.environ.get("LUMEN_CLOUD_SYNC_URL") or "").strip()
    if not raw:
        raise SystemExit("LUMEN_CLOUD_SYNC_URL is not set")
    if raw.startswith("libsql://"):
        host = raw[len("libsql://") :].split("/", 1)[0]
        return f"https://{host}/v2/pipeline"
    if raw.startswith("https://"):
        base = raw.rstrip("/")
        return base if base.endswith("/v2/pipeline") else f"{base}/v2/pipeline"
    raise SystemExit(f"Unsupported LUMEN_CLOUD_SYNC_URL scheme: {raw}")


def auth_token_from_env() -> str:
    token = (os.environ.get("LUMEN_CLOUD_SYNC_AUTH_TOKEN") or "").strip()
    if not token:
        raise SystemExit("LUMEN_CLOUD_SYNC_AUTH_TOKEN is not set")
    return token


def strip_sql_comments(text: str) -> str:
    """Remove `--` and `/* */` comments so semicolons inside comments do not split statements."""
    out: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        if i + 1 < n and text[i : i + 2] == "--":
            while i < n and text[i] != "\n":
                i += 1
            continue
        if i + 1 < n and text[i : i + 2] == "/*":
            end = text.find("*/", i + 2)
            if end == -1:
                break
            i = end + 2
            continue
        out.append(text[i])
        i += 1
    return "".join(out)


def split_sql_statements(text: str) -> list[str]:
    """Split on semicolons outside of single-quoted strings (good enough for our DDL files)."""
    cleaned = strip_sql_comments(text)
    parts: list[str] = []
    buf: list[str] = []
    in_single = False
    i = 0
    while i < len(cleaned):
        ch = cleaned[i]
        if ch == "'" and not in_single:
            in_single = True
            buf.append(ch)
        elif ch == "'" and in_single:
            if i + 1 < len(cleaned) and cleaned[i + 1] == "'":
                buf.append("''")
                i += 1
            else:
                in_single = False
                buf.append(ch)
        elif ch == ";" and not in_single:
            stmt = "".join(buf).strip()
            if stmt:
                parts.append(stmt)
            buf = []
        else:
            buf.append(ch)
        i += 1
    tail = "".join(buf).strip()
    if tail:
        parts.append(tail)
    return parts


def post_pipeline(url: str, token: str, requests: list[dict]) -> dict:
    payload = json.dumps({"requests": requests})
    if shutil.which("curl"):
        proc = subprocess.run(
            [
                "curl",
                "-sS",
                "-f",
                "-X",
                "POST",
                url,
                "-H",
                f"Authorization: Bearer {token}",
                "-H",
                "Content-Type: application/json",
                "-d",
                payload,
            ],
            capture_output=True,
            text=True,
        )
        if proc.returncode != 0:
            detail = (proc.stderr or proc.stdout or "").strip()
            raise SystemExit(f"Turso pipeline curl failed: {detail}")
        body = proc.stdout
    else:
        req = urllib.request.Request(
            url,
            data=payload.encode("utf-8"),
            method="POST",
            headers={
                "Authorization": f"Bearer {token}",
                "Content-Type": "application/json",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=120) as resp:
                body = resp.read().decode("utf-8")
        except urllib.error.HTTPError as e:
            detail = e.read().decode("utf-8", errors="replace")
            raise SystemExit(f"HTTP {e.code} from Turso pipeline: {detail}") from e
        except urllib.error.URLError as e:
            raise SystemExit(f"Turso pipeline request failed: {e}") from e

    try:
        return json.loads(body)
    except json.JSONDecodeError as e:
        raise SystemExit(f"Invalid JSON from Turso pipeline: {body[:400]}") from e


def first_error_message(response: dict) -> str | None:
    for item in response.get("results") or []:
        if isinstance(item, dict) and item.get("type") == "error":
            err = item.get("error") or {}
            msg = err.get("message") or json.dumps(err)
            return str(msg)
    return None


def execute_statements(url: str, token: str, statements: list[str], batch_size: int) -> None:
    total = len(statements)
    for start in range(0, total, batch_size):
        chunk = statements[start : start + batch_size]
        requests = [{"type": "execute", "stmt": {"sql": sql}} for sql in chunk]
        requests.append({"type": "close"})
        response = post_pipeline(url, token, requests)
        err = first_error_message(response)
        if err:
            idx = start + 1
            preview = chunk[0].splitlines()[0][:120]
            raise SystemExit(
                f"Turso rejected statement {idx}/{total} ({preview!r}): {err}"
            )
        end = min(start + len(chunk), total)
        print(f"  applied statements {start + 1}–{end} of {total}")


def load_sql_file(path: Path) -> list[str]:
    text = path.read_text(encoding="utf-8")
    return split_sql_statements(text)


def main() -> None:
    parser = argparse.ArgumentParser(description="Run SQL against Turso HTTP pipeline")
    parser.add_argument(
        "--file",
        action="append",
        type=Path,
        dest="files",
        help="SQL file to execute (repeatable)",
    )
    parser.add_argument(
        "--execute",
        action="append",
        dest="inline",
        default=[],
        help="Single SQL statement (repeatable)",
    )
    parser.add_argument(
        "--batch-size",
        type=int,
        default=20,
        help="Execute requests per pipeline POST (default: 20)",
    )
    args = parser.parse_args()

    if not args.files and not args.inline:
        parser.error("pass --file and/or --execute")

    url = pipeline_url_from_env()
    token = auth_token_from_env()

    statements: list[str] = []
    for f in args.files or []:
        if not f.is_file():
            raise SystemExit(f"SQL file not found: {f}")
        statements.extend(load_sql_file(f))
    statements.extend(args.inline)

    if not statements:
        print("No SQL statements to run.")
        return

    print(f"Turso pipeline: {url}")
    print(f"Running {len(statements)} statement(s)…")
    execute_statements(url, token, statements, max(1, args.batch_size))
    print("Done.")


if __name__ == "__main__":
    main()
