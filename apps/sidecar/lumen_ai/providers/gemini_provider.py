"""Google Gemini for summarization."""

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
from lumen_ai.providers.deps import import_gemini

logger = logging.getLogger(__name__)

_MODEL = "gemini-2.0-flash"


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
    genai = import_gemini()

    guide = combined_template_guidance(template, template_extra_guidance)
    preamble = "\n\n".join(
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
    prompt = preamble + (
        "\n\n---\n"
        f"{nip}\n\n"
        f"Template id: {template}\n\n"
        f"Transcript:\n{transcript_text}\n\n"
        "Produce ONLY JSON per the schema. No prose before or after."
    )

    genai.configure(api_key=api_key)
    model = genai.GenerativeModel(_MODEL)
    response = model.generate_content(
        prompt,
        generation_config={
            "max_output_tokens": summary_completion_max_tokens(detail_level),
            "temperature": 0.2,
        },
    )
    raw = getattr(response, "text", None) or str(response.candidates or "")
    raw = raw.strip()
    if raw.startswith("```"):
        raw = raw.removeprefix("```json").removeprefix("```").removesuffix("```").strip()
    logger.debug("[gemini] raw prefix: %s", raw[:220])
    return json.loads(raw)

