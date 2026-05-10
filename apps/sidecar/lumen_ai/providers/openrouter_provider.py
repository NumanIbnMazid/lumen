"""OpenRouter (OpenAI-compatible API) summarization provider."""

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

_BASE_URL = "https://openrouter.ai/api/v1"
_DEFAULT_MODEL = "openrouter/free"


def _strip_json_fence(raw: str) -> str:
    text = raw.strip()
    if text.startswith("```"):
        text = text.removeprefix("```json").removeprefix("```")
        if text.endswith("```"):
            text = text[:-3]
    return text.strip()


def generate_summary(
    *,
    transcript_text: str,
    template: str,
    api_key: str,
    model: str = _DEFAULT_MODEL,
    output_language: str = "en",
    detail_level: str = "standard",
    extra_instructions: str = "",
    template_extra_guidance: str | None = None,
) -> dict[str, object]:
    openai_cls = openai_client_cls()

    guide = combined_template_guidance(template, template_extra_guidance)
    system = "\n\n".join(
        [
            system_role(),
            summary_json_instructions(),
            detail_instructions(detail_level),
            language_instruction(language_display(output_language)),
            f"Meeting template emphasis: {template}. {guide}",
            *(
                [f"Additional user instructions:\n{extra_instructions.strip()}"]
                if extra_instructions.strip()
                else []
            ),
        ]
    )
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

    client = openai_cls(
        api_key=api_key,
        base_url=_BASE_URL,
        default_headers={
            "HTTP-Referer": "http://localhost",
            "X-OpenRouter-Title": "Lumen",
        },
    )
    resp = client.chat.completions.create(
        model=(model or _DEFAULT_MODEL),
        messages=[
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
        response_format={"type": "json_object"},
        temperature=0.2,
        top_p=0.9,
        max_tokens=4096,
    )
    raw = _strip_json_fence(resp.choices[0].message.content or "{}")
    logger.debug("[openrouter] raw response prefix: %s", raw[:200])
    try:
        return json.loads(raw)
    except json.JSONDecodeError as first_err:
        logger.warning("[openrouter] invalid json, attempting one-shot repair: %s", first_err)
        repair_system = (
            "Malformed JSON repair mode. Emit exactly one syntactically valid JSON object. "
            "No conversational text, markdown fences, model talk, or preamble."
        )
        repair_user = (
            "Normalize the following into strict JSON object syntax only — "
            "preserve keys and string values where possible:\n\n"
            f"{raw}"
        )
        repair_resp = client.chat.completions.create(
            model=(model or _DEFAULT_MODEL),
            messages=[
                {"role": "system", "content": repair_system},
                {"role": "user", "content": repair_user},
            ],
            response_format={"type": "json_object"},
            temperature=0.0,
            max_tokens=summary_completion_max_tokens(detail_level),
        )
        repaired = _strip_json_fence(repair_resp.choices[0].message.content or "{}")
        logger.debug("[openrouter] repaired json prefix: %s", repaired[:200])
        return json.loads(repaired)
