# Lumen prompt library

Editable copy used by the sidecar (`POST /summarize`) and mirrored by the desktop app when using AssemblyAI LLM Gateway (Rust reads the same files at compile time).

## Layout

| Path | Purpose |
|------|---------|
| `summarize/system_role.md` | Assistant role, accuracy rules, grounding |
| `summarize/json_contract.md` | JSON-only response schema + quality bars |
| `summarize/detail_*.md` | Global length/depth: `concise`, `standard`, `detailed` |
| `summarize/language_instruction.md` | Template with `{language_name}` |
| `summarize/retry_empty_extra.md` | Stricter instructions when the model returns an empty shell |
| `summarize/custom_template_intro.md` | Prefix when `template` is `custom` (before user blueprint) |
| `summarize/template_guidance/<id>.md` | Emphasis for built-in template ids (`meeting`, `interview`, …) |
| `gateway/` | **Deprecated folder** — gateway uses `../summarize/*` via includes; reserved for future gateway-only lines |

Change only these files to tune prompts; Python assembles the final system message from them.
