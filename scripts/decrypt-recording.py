#!/usr/bin/env python3
"""Decrypt a Lumen recording (.wav.enc) so you can play it outside the app.

Usage:
  python3 scripts/decrypt-recording.py ~/.lumen/recordings/<meeting>/<file>.wav.enc

Output: <file>.wav next to the encrypted file. Open it with any audio player.

Requires: cryptography (pip install cryptography) — pre-installed in the
sidecar venv, so you can also run:
  apps/sidecar/.venv/bin/python scripts/decrypt-recording.py <path>
"""

from __future__ import annotations

import os
import sys
from pathlib import Path

from cryptography.hazmat.primitives.ciphers.aead import AESGCM

KEY_PATH = Path.home() / ".lumen" / "dev.key"
NONCE_LEN = 12


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 1

    enc_path = Path(sys.argv[1]).expanduser()
    if not enc_path.exists():
        print(f"error: file not found: {enc_path}", file=sys.stderr)
        return 1

    if not KEY_PATH.exists():
        print(f"error: key not found at {KEY_PATH}", file=sys.stderr)
        print("(the key is created the first time you record in the app)", file=sys.stderr)
        return 1

    key = KEY_PATH.read_bytes()
    if len(key) != 32:
        print(f"error: key length is {len(key)}, expected 32 bytes", file=sys.stderr)
        return 1

    blob = enc_path.read_bytes()
    if len(blob) < NONCE_LEN + 16:
        print("error: ciphertext too short", file=sys.stderr)
        return 1

    nonce, ciphertext = blob[:NONCE_LEN], blob[NONCE_LEN:]
    try:
        plaintext = AESGCM(key).decrypt(nonce, ciphertext, None)
    except Exception as e:
        print(f"error: decryption failed: {e}", file=sys.stderr)
        return 1

    out_path = enc_path.with_suffix("")  # strips .enc → .wav
    if out_path.suffix != ".wav":
        out_path = out_path.with_suffix(".wav")
    out_path.write_bytes(plaintext)
    print(f"decrypted → {out_path}")
    print(f"  size: {len(plaintext):,} bytes")
    print(f"  open: open '{out_path}'" if os.uname().sysname == "Darwin" else f"  open: xdg-open '{out_path}'")
    return 0


if __name__ == "__main__":
    sys.exit(main())
