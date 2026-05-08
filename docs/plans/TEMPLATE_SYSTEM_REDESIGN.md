# Summary Template System Redesign

## Goal

Move template management out of global Settings and into the Session Summary experience so users can choose, search, apply, and author templates in-context while reviewing a session.

## UX scope

1. Remove template controls from `Settings`.
2. In Summary page header:
   - searchable template selector
   - `View all` and `Create new` actions
3. Add full-screen template manager modal:
   - sidebar categories: `Default`, `Personal`
   - rich template schema:
     - title
     - created-by (`You` / `Lumen`)
     - icon (fixed picker, 30 options)
     - session context
     - ordered sections (`title` + optional details)
   - sections support:
     - expand/collapse
     - drag reorder
   - autosave edits (no explicit Save button)
   - apply selected template to current summary generation workflow

## Prompt effectiveness requirements

Template data must reach the LLM prompt path:

- Personal templates store structured fields and synthesized guidance text.
- Rust summary pipeline resolves `custom:<id>` to sidecar `template=custom` + `template_extra_guidance`.
- If a system template is not a native sidecar id, it is persisted as personal `custom` then applied (so guidance still flows into prompt).

## Default template quality notes

Default templates are designed with common prompt-engineering principles:

- explicit audience/context framing
- ordered sections to reduce model drift
- concise constraints with specific output expectations
- action/decision/risk emphasis for operational clarity

Included defaults cover:

- General Meeting
- Technical Product Meeting
- Client Meeting
- Product Meeting
- Interview
- Sales Discovery
- Product Demo
- Daily Standup
- Coaching / 1:1

## App branding

Introduce a single app-name constant in desktop code (`src/lib/brand.ts`) and use it in template-system copy.

## Follow-ups

1. Migrate remaining hardcoded “Lumen” strings across desktop surfaces to `APP_NAME`.
2. Add template analytics (usage by template id).
3. Add import/export + version history for personal templates.

