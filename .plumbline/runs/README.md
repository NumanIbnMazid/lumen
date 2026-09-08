# Plumbline run records

Each run's `published/` directory is the reviewed, versioned record of its goal, plan, decisions, reviews and verification. Snapshots state their date and whether work is unfinished; a record in git is not a completion claim.

Working checkpoints, process state, raw terminal captures, local environment files and unsanitized test captures remain ignored. They can contain credentials, machine paths or test content and are not suitable repository artifacts. Refresh the published record when a meaningful work boundary changes the result. Keep failed and skipped checks explicit.
