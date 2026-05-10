"""Claude (Anthropic) provider for summary generation."""

from __future__ import annotations

import json
import logging

from lumen_ai.prompts.summary import (
    combined_template_guidance,
    detail_instructions,
    language_display,
    language_instruction,
    recap_user_turn_prefix,
    summary_completion_max_tokens,
    summary_json_instructions,
    system_role,
)
from lumen_ai.providers.deps import import_anthropic

logger = logging.getLogger(__name__)

_MODEL = "claude-sonnet-4-20250514"


def generate_summary(
    *,
    transcript_text: str,
    template: str,
    api_key: str,
    output_language: str = "en",
    detail_level: str = "standard",
    extra_instructions: str = "",
    template_extra_guidance: str | None = None,
) -> dict[str, object]:
    """Call Claude to produce a structured meeting summary."""
    anthropic = import_anthropic()

    guide = combined_template_guidance(template, template_extra_guidance)
    blocks = [
        system_role(),
        summary_json_instructions(),
        detail_instructions(detail_level),
        language_instruction(language_display(output_language)),
        f"Meeting template emphasis: {template}. {guide}",
    ]
    if extra_instructions.strip():
        blocks.append(f"Additional user instructions:\n{extra_instructions.strip()}")
    system = "\n\n".join(blocks)
    nip = recap_user_turn_prefix().strip()
    user = (
        f"{nip}\n\n"
        f"Template id: {template}\n\n"
        f"Transcript:\n{transcript_text}\n\n"
        "Produce the summary JSON now."
    )

    client = anthropic.Anthropic(api_key=api_key)
    message = client.messages.create(
        model=_MODEL,
        max_tokens=summary_completion_max_tokens(detail_level),
        temperature=0.2,
        system=system,
        messages=[{"role": "user", "content": user}],
    )
    raw = message.content[0].text.strip()
    logger.debug("[claude] raw response prefix: %s", raw[:200])
    return json.loads(raw)

