"""Ollama provider for summary generation."""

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
from lumen_ai.providers.deps import import_ollama

logger = logging.getLogger(__name__)

_DEFAULT_MODEL = "llama3.2"


def generate_summary(
    *,
    transcript_text: str,
    template: str,
    model: str = _DEFAULT_MODEL,
    host: str = "http://localhost:11434",
    output_language: str = "en",
    detail_level: str = "standard",
    extra_instructions: str = "",
    template_extra_guidance: str | None = None,
) -> dict[str, object]:
    """Call a local Ollama model to produce structured meeting summaries."""
    ollama = import_ollama()

    guide = combined_template_guidance(template, template_extra_guidance)
    prompt_parts = [
        system_role(),
        summary_json_instructions(),
        detail_instructions(detail_level),
        language_instruction(language_display(output_language)),
        f"Meeting template emphasis: {template}. {guide}",
    ]
    if extra_instructions.strip():
        prompt_parts.append(f"Additional user instructions:\n{extra_instructions.strip()}")
    preamble = "\n\n".join(prompt_parts)
    nip = recap_user_turn_prefix().strip()
    prompt = (
        f"{preamble}\n\n---\n"
        f"{nip}\n\n"
        f"Template id: {template}\n\n"
        f"Transcript:\n{transcript_text}\n\n"
        "Respond with ONLY JSON — no prose before or after."
    )

    client = ollama.Client(host=host)
    response = client.generate(
        model=model,
        prompt=prompt,
        stream=False,
        options={
            "temperature": 0.15,
            "num_predict": summary_completion_max_tokens(detail_level),
        },
    )
    raw = response["response"].strip()
    if raw.startswith("```"):
        raw = raw.removeprefix("```json").removeprefix("```").removesuffix("```").strip()
    logger.debug("[ollama] raw prefix: %s", raw[:200])
    return json.loads(raw)  # type: ignore[no-any-return]
