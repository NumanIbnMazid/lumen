"""Optional heavyweight deps — fail fast with install hints for the sidecar venv."""

from __future__ import annotations


SIDEPIP = (
    "Install apps/sidecar dependencies first "
    "(from repo root: cd apps/sidecar && pip install -e .)."
)


def import_anthropic():
    """Anthropic Claude SDK."""
    try:
        import anthropic  # type: ignore[import-untyped]

        return anthropic
    except ModuleNotFoundError as e:
        raise ImportError(
            f"{SIDEPIP} Missing anthropic (pip install anthropic)."
        ) from e


def openai_client_cls():
    """OpenAI SDK client class."""
    try:
        from openai import OpenAI

        return OpenAI
    except ModuleNotFoundError as e:
        raise ImportError(f"{SIDEPIP} Missing openai (pip install openai).") from e


def import_gemini():
    """Google Generative AI SDK."""
    try:
        import google.generativeai as genai

        return genai
    except ModuleNotFoundError as e:
        raise ImportError(
            f"{SIDEPIP} Missing google-generativeai (pip install google-generativeai)."
        ) from e


def import_ollama():
    """Ollama Python client."""
    try:
        import ollama  # type: ignore[import-untyped]

        return ollama
    except ModuleNotFoundError as e:
        raise ImportError(f"{SIDEPIP} Missing ollama (pip install ollama).") from e
