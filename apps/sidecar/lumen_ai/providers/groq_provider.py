"""Groq (OpenAI-compatible API) for summarization."""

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
from lumen_ai.providers.deps import openai_client_cls

logger = logging.getLogger(__name__)

_MODEL = "llama-3.3-70b-versatile"
_BASE_URL = "https://api.groq.com/openai/v1"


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
    openai_cls = openai_client_cls()

    guide = combined_template_guidance(template, template_extra_guidance)
    sys_parts = [
        system_role(),
        summary_json_instructions(),
        detail_instructions(detail_level),
        language_instruction(language_display(output_language)),
        f"Meeting template emphasis: {template}. {guide}",
    ]
    if extra_instructions.strip():
        sys_parts.append(f"Additional user instructions:\n{extra_instructions.strip()}")
    system = "\n\n".join(sys_parts)

    nip = recap_user_turn_prefix().strip()
    user = (
        f"{nip}\n\n"
        "STRICT REQUIREMENTS:\n"
        "- Preserve template-provided section structure/order.\n"
        "- Apply requested detail level inside each section.\n"
        "- Return ONLY valid JSON object matching schema.\n\n"
        f"Template id: {template}\n\n"
        f"Transcript (timestamped):\n{transcript_text}\n\n"
        "Produce valid JSON matching the schema now."
    )

    client = openai_cls(api_key=api_key, base_url=_BASE_URL)
    resp = client.chat.completions.create(
        model=_MODEL,
        messages=[
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
        response_format={"type": "json_object"},
        temperature=0.2,
        top_p=0.9,
        max_tokens=summary_completion_max_tokens(detail_level),
    )
    raw = resp.choices[0].message.content or "{}"
    raw = raw.strip()
    logger.debug("[groq] raw response prefix: %s", raw[:200])
    return json.loads(raw)
