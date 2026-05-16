"""Entry point for the Lumen AI sidecar process.

The Rust host spawns this module and reads the first stdout line to discover
the port. Per architecture §11: sidecar binds to 127.0.0.1 only.
"""

from __future__ import annotations

import logging
import os
import socket
import sys
import threading

# Route HuggingFace Hub downloads (used by pyannote.audio in api/diarize.py)
# into the same directory as the Whisper models so a single LUMEN_MODEL_DIR
# fully describes where on-disk model state lives. Must happen *before* any
# pyannote / huggingface_hub import.
if _model_dir := os.environ.get("LUMEN_MODEL_DIR"):
    os.environ.setdefault("HF_HOME", _model_dir)
    os.environ.setdefault("HF_HUB_CACHE", os.path.join(_model_dir, "hub"))

import uvicorn  # noqa: E402
from fastapi import FastAPI  # noqa: E402

from lumen_ai.api import router  # noqa: E402

logger = logging.getLogger(__name__)

app = FastAPI(title="Lumen AI Sidecar", version="0.1.0")
app.include_router(router)


def _find_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def _watch_parent_stdin() -> None:
    """Exit when stdin closes — the Rust host pipes our stdin and keeps the
    write end open for as long as it's alive. If the host crashes or quits,
    the OS closes the pipe and our read returns EOF, which means the Tauri
    process is gone and we'd otherwise become a 762 MB orphan."""
    try:
        while sys.stdin.buffer.read(4096):
            pass
    except (OSError, ValueError):
        pass
    print("[lumen] parent stdin closed; exiting", file=sys.stderr, flush=True)
    # Hard exit: clean uvicorn shutdown from a non-main thread is fragile and
    # we just want the process gone.
    os._exit(0)


if __name__ == "__main__":
    logging.basicConfig(
        level=logging.INFO,
        format="%(asctime)s %(levelname)s %(name)s: %(message)s",
    )
    host = os.environ.get("SIDECAR_HOST", "127.0.0.1")
    port_env = os.environ.get("SIDECAR_PORT", "0")
    port = int(port_env) if port_env != "0" else _find_free_port()
    logger.info(
        "[lumen] sidecar startup cache dirs hf_home=%s hf_hub_cache=%s",
        os.environ.get("HF_HOME"),
        os.environ.get("HF_HUB_CACHE"),
    )

    # Opt-in via env var: only the Rust launcher sets this. Manual runs (where
    # stdin is a TTY or /dev/null) wouldn't want the sidecar to die when stdin
    # is closed by the shell.
    if os.environ.get("LUMEN_PARENT_WATCHDOG") == "1":
        threading.Thread(target=_watch_parent_stdin, daemon=True).start()

    # Signal readiness to the Rust host — must be flushed before uvicorn starts.
    print(f"LUMEN_PORT={port}", flush=True)
    sys.stdout.flush()

    uvicorn.run(
        app,
        host=host,
        port=port,
        log_level="info",
        access_log=True,
        limit_concurrency=4,
    )
