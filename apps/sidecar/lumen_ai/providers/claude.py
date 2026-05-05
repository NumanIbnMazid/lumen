"""Claude (Anthropic) provider for summary generation."""

from __future__ import annotations

import json
import logging

logger = logging.getLogger(__name__)

_MODEL = "claude-sonnet-4-6"


def generate_summary(
    *,
    transcript_text: str,
    template: str,
    api_key: str,
) -> dict[str, object]:
    """Call Claude to produce a structured meeting summary.

    Returns a dict matching SummarizeResponse schema.
    """
    import anthropic  # type: ignore[import-untyped]

    system = (
        "You are an expert meeting analyst. "
        "Return ONLY a JSON object — no markdown fences, no prose. "
        "Schema: "
        '{"title": str, "sections": [{"title": str, "content": str}], '
        '"action_items": [str], "key_timestamps": [{"label": str, "time_s": float}]}'
    )
    user = (
        f"Template: {template}\n\n"
        f"Transcript:\n{transcript_text}\n\n"
        "Produce the summary JSON now."
    )

    client = anthropic.Anthropic(api_key=api_key)
    message = client.messages.create(
        model=_MODEL,
        max_tokens=2048,
        system=system,
        messages=[{"role": "user", "content": user}],
    )
    raw = message.content[0].text.strip()
    logger.debug("[claude] raw response: %s", raw[:200])
    return json.loads(raw)  # type: ignore[no-any-return]
