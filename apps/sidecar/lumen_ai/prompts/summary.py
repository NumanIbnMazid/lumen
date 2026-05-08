"""Instructions for structured meeting summaries (shared across LLM providers)."""

from __future__ import annotations

TEMPLATE_GUIDANCE: dict[str, str] = {
    "meeting": (
        "General business meeting: decisions, rationale, risks, follow-ups. "
        "Balance discussion recap with actionable outcomes."
    ),
    "interview": (
        "Job interview style: candidate strengths, gaps, role fit, red flags, "
        "recommended next steps for the hiring team."
    ),
    "lecture": (
        "Educational lecture: core concepts taught, definitions, examples, "
        "and suggested further reading if implied."
    ),
    "standup": (
        "Daily stand-up: yesterday, today, blockers per person — compact lists."
    ),
    "brainstorm": (
        "Ideation session: themes, prioritized ideas, wildcards, consensus vs open questions."
    ),
    "1on1": (
        "Manager 1:1: employee themes, commitments, morale signals, coaching notes."
    ),
    "client": (
        "Client-facing meeting: stakeholder objectives, scope changes, objections, "
        "promises made (explicit or implied), contractual or commercial sensitivities."
    ),
    "product": (
        "Product discovery or review: user problems discussed, prioritized bets, metrics, experiment ideas."
    ),
    "sales": (
        "Sales call: pains, budgets, timelines, objections, competitor mentions, predicted close risks."
    ),
    "engineering": (
        "Engineering sync: architecture or technical decisions, trade-offs, defects, infra work, owners."
    ),
    "weekly_sync": (
        "Recurring team sync: KPIs or goals mentioned, milestones, recurring blockers, cross-team asks."
    ),
}


def combined_template_guidance(
    template: str,
    template_extra_guidance: str | None,
) -> str:
    """Narrative block merged into 'Meeting template emphasis' (built-ins + optional custom body)."""
    extra = (template_extra_guidance or "").strip()
    if template == "custom":
        if not extra:
            return TEMPLATE_GUIDANCE["meeting"]
        return (
            "User-defined CUSTOM recap template — follow it faithfully while still returning valid JSON. "
            "Blueprint:\n\n"
            + extra
        )
    base = TEMPLATE_GUIDANCE.get(template, TEMPLATE_GUIDANCE["meeting"])
    if extra:
        return f"{base}\n\nAdditional structuring instructions:\n{extra}"
    return base


def summary_json_instructions() -> str:
    """JSON-only response contract (append across providers)."""

    return (
        "Return ONLY a JSON object — no markdown fences, no commentary. "
        "Schema: {\n"
        '  "title": string — short recap document headline (# line in UI; plain text, no Markdown prefix),\n'
        '  "session_list_title": string|null — optional: a concise phrase (prefer ≤64 chars, no hashtags) '
        "that names this recording for browsing in a session list. "
        "Write it like a notebook title humans scan quickly (topic + optional context). "
        "Use the same language as the rest of the summary. "
        "When you have a good label, set this even if it is similar to `title`. "
        "Use null only if you truly cannot infer a label from the transcript.\n"
        '  "sections": [{\n'
        '    "title": string — plain section label shown in the recap shell (no #-prefix),\n'
        '    "content": string — the section body in GitHub-Flavored Markdown: use '
        '"###" subheadings inside the body, bullet/numbered lists, **bold**, '
        "inline `code`, fenced code blocks when quoting technical detail, links when useful.\n"
        '    "speakers": [string] — display names spoken here (subset of transcript),\n'
        '    "start_time_s": number|null — approximate start timestamp in seconds for this cluster,\n'
        '    "end_time_s": number|null,\n'
        '    "transcript_evidence": string|null — 1–3 short verbatim quotes supporting the section,\n'
        "  }],\n"
        '  "action_items": [string],\n'
        '  "key_timestamps": [{"label": string, "time_s": number}]\n'
        "}\n"
        "IMPORTANT: For every template type, always use rich Markdown in each section's `content` "
        '(structure with lists and subheadings; never return a single undifferentiated paragraph '
        "unless the meeting truly had no detail). "
        "The requested detail level is a global requirement and must control depth in every section. "
        "When a template provides a specific section structure/order, preserve that structure/order. "
        "Detail level controls density inside sections, not whether required sections are skipped. "
        "Do not duplicate the section `title` as a heading inside `content` "
        "(UI adds the section heading). "
        "When action items exist, phrasing may be plain text; optional final section content can use bullet lists. "
        "Use null when unknown. Sections should resemble professional meeting-notes tools "
        '(agenda/topics, decisions, risks, owners).'
    )


def detail_instructions(level: str) -> str:
    lvl = level.lower().strip()
    if lvl == "concise":
        return (
            "GLOBAL DETAIL LEVEL (HIGHEST PRIORITY): CONCISE.\n"
            "Apply this across ALL sections.\n"
            "- Keep only high-signal points.\n"
            "- Prefer compact bullets over paragraphs.\n"
            "- Keep each section short (1-3 bullets, each bullet ideally <= 14 words).\n"
            "- Keep total output brief (target <= 220 words, hard cap 320 words).\n"
            "- Keep template-provided sections/order; compress content within each section.\n"
            "- Skip long rationale, storytelling, and repetition."
            "\nSELF-CHECK BEFORE FINAL JSON:\n"
            "- If output exceeds concise limits, compress aggressively and remove low-value detail.\n"
            "- Keep decisions, risks, and actions; drop background narration.\n"
            "- Ensure required template sections are still present."
        )
    if lvl == "detailed":
        return (
            "GLOBAL DETAIL LEVEL (HIGHEST PRIORITY): DETAILED.\n"
            "Apply this across ALL sections.\n"
            "- Expand context, rationale, and implications.\n"
            "- Include concrete examples/evidence from the transcript where available.\n"
            "- Capture nuanced trade-offs, risks, and follow-through.\n"
            "- Keep template-provided sections/order; expand depth within each section.\n"
            "- Keep structure readable (subheadings + bullets), but do not be terse."
            "\nSELF-CHECK BEFORE FINAL JSON:\n"
            "- Ensure each important topic has context + rationale + next-step clarity.\n"
            "- Ensure required template sections are still present."
        )
    return (
        "GLOBAL DETAIL LEVEL (HIGHEST PRIORITY): STANDARD.\n"
        "Apply this across ALL sections.\n"
        "- Balanced depth: concise enough to scan, detailed enough to be actionable.\n"
        "- Use short explanatory sentences plus bullets.\n"
        "- Include key rationale, but avoid exhaustive narration."
        "\nSELF-CHECK BEFORE FINAL JSON:\n"
        "- Ensure summary is neither terse like concise nor exhaustive like detailed."
    )


def summary_completion_max_tokens(detail_level: str) -> int:
    """Map UI detail level to provider completion cap (fewer tokens = faster decoding, shorter answers)."""
    lvl = (detail_level or "standard").strip().lower()
    if lvl == "concise":
        return 2400
    if lvl == "detailed":
        return 6144
    return 3840


def language_instruction(language_name: str) -> str:
    return f"Write the ENTIRE summary in {language_name} (maintain Markdown where useful)."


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
