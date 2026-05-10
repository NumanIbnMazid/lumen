"""Instructions for structured meeting summaries (shared across LLM providers).

Prompt prose lives under `lumen_ai/prompt_library/` so it can be edited without code changes.
"""

from __future__ import annotations

from lumen_ai.prompts.load import prompt_text


def system_role() -> str:
    """Assistant role + accuracy / grounding rules."""
    return prompt_text("summarize", "system_role.md")


def recap_user_turn_prefix() -> str:
    """Prepended to the user-facing turn that carries transcript + template slug (every provider)."""
    return prompt_text("summarize", "user_non_interactive.md")


def summary_json_instructions() -> str:
    """JSON-only response contract (append across providers)."""
    return prompt_text("summarize", "json_contract.md")


def retry_empty_extra_block() -> str:
    """Appended when retrying after an empty model payload."""
    return prompt_text("summarize", "retry_empty_extra.md")


def _builtin_guidance_paragraph(template_key: str) -> str:
    """Load built-in template emphasis; fall back to meeting."""
    try:
        return prompt_text("summarize", "template_guidance", f"{template_key}.md")
    except FileNotFoundError:
        return prompt_text("summarize", "template_guidance", "meeting.md")


def combined_template_guidance(
    template: str,
    template_extra_guidance: str | None,
) -> str:
    """Narrative block merged into 'Meeting template emphasis' (built-ins + optional custom body)."""
    extra = (template_extra_guidance or "").strip()
    intro = prompt_text("summarize", "custom_template_intro.md").rstrip()
    if template == "custom":
        if not extra:
            return _builtin_guidance_paragraph("meeting")
        return f"{intro}\n\n{extra}"
    base = _builtin_guidance_paragraph(template)
    if extra:
        return f"{base}\n\nAdditional structuring instructions:\n{extra}"
    return base


def detail_instructions(level: str) -> str:
    lvl = level.lower().strip()
    if lvl == "concise":
        return prompt_text("summarize", "detail_concise.md")
    if lvl == "detailed":
        return prompt_text("summarize", "detail_detailed.md")
    return prompt_text("summarize", "detail_standard.md")


def summary_completion_max_tokens(detail_level: str) -> int:
    """Map UI detail level to provider completion cap (fewer tokens = faster decoding, shorter answers)."""
    lvl = (detail_level or "standard").strip().lower()
    if lvl == "concise":
        return 2400
    if lvl == "detailed":
        return 6144
    return 3840


def language_instruction(language_name: str) -> str:
    raw = prompt_text("summarize", "language_instruction.md")
    return raw.format(language_name=language_name)


def language_display(code: str) -> str:
    names = {
        "en": "English",
        "es": "Spanish",
        "fr": "French",
        "de": "German",
        "bn": "Bengali",
        "hi": "Hindi",
        "ja": "Japanese",
        "zh": "Chinese",
        "ar": "Arabic",
        "pt": "Portuguese",
        "ru": "Russian",
        "it": "Italian",
        "ko": "Korean",
        "nl": "Dutch",
    }
    return names.get(code.lower().strip(), code)
