"""Load editable prompt text from `lumen_ai/prompt_library/` (Markdown, plain text)."""

from __future__ import annotations

import sys
from functools import lru_cache
from pathlib import Path

if hasattr(sys, "_MEIPASS"):
    # PyInstaller one-dir / one-file extract path
    _PROMPT_ROOT = Path(getattr(sys, "_MEIPASS")) / "lumen_ai" / "prompt_library"
else:
    _PROMPT_ROOT = Path(__file__).resolve().parent.parent / "prompt_library"


def prompt_root() -> Path:
    return _PROMPT_ROOT


@lru_cache(maxsize=128)
def prompt_text(*relative_parts: str) -> str:
    """Return UTF-8 file contents under prompt_library/, stripped of leading/trailing whitespace."""
    path = _PROMPT_ROOT.joinpath(*relative_parts)
    if not path.is_file():
        msg = f"Missing prompt file: {path.relative_to(_PROMPT_ROOT)}"
        raise FileNotFoundError(msg)
    return path.read_text(encoding="utf-8").strip()


def prompt_text_optional(*relative_parts: str, fallback: str) -> str:
    try:
        return prompt_text(*relative_parts)
    except FileNotFoundError:
        return fallback
