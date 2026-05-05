"""Entry point for the Lumen AI sidecar process.

The Rust host spawns this module and reads the first stdout line to discover
the port. Per architecture §11: sidecar binds to 127.0.0.1 only.
"""

import socket
import sys

import uvicorn
from fastapi import FastAPI

from lumen_ai.api import router

app = FastAPI(title="Lumen AI Sidecar", version="0.1.0")
app.include_router(router)


def _find_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


if __name__ == "__main__":
    import os

    host = os.environ.get("SIDECAR_HOST", "127.0.0.1")
    port_env = os.environ.get("SIDECAR_PORT", "0")
    port = int(port_env) if port_env != "0" else _find_free_port()

    # Signal readiness to the Rust host — must be flushed before uvicorn starts.
    print(f"LUMEN_PORT={port}", flush=True)
    sys.stdout.flush()

    uvicorn.run(
        app,
        host=host,
        port=port,
        log_level="warning",
        access_log=False,
    )
