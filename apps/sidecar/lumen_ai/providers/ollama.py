"""Ollama provider for summary generation."""

from __future__ import annotations

import json
import logging

logger = logging.getLogger(__name__)

_DEFAULT_MODEL = "llama3.2"


def generate_summary(
    *,
    transcript_text: str,
    template: str,
    model: str = _DEFAULT_MODEL,
    host: str = "http://localhost:11434",
) -> dict[str, object]:
    """Call a local Ollama model to produce a structured meeting summary.

    Returns a dict matching SummarizeResponse schema.
    """
    import ollama  # type: ignore[import-untyped]

    prompt = (
        f"You are an expert meeting analyst. Template: {template}\n\n"
        f"Transcript:\n{transcript_text}\n\n"
        "Return ONLY a JSON object — no markdown fences, no prose. "
        'Schema: {"title": str, "sections": [{"title": str, "content": str}], '
        '"action_items": [str], "key_timestamps": [{"label": str, "time_s": float}]}'
    )

    client = ollama.Client(host=host)
    response = client.generate(model=model, prompt=prompt, stream=False)
    raw = response["response"].strip()
    logger.debug("[ollama] raw response: %s", raw[:200])
    return json.loads(raw)  # type: ignore[no-any-return]
