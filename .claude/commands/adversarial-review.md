This wrapper requires local BMALPH assets under `_bmad/`, which this repository intentionally keeps out of git. If `_bmad/` is missing in a fresh clone or workspace, run `make bmalph-setup` first, or `bmalph upgrade --force` if BMALPH is already installed for this repo (then rerun `make bmalph-setup` to restore the `specs/` planning path defaults).

Read and execute the workflow/task at `_bmad/core/skills/bmad-review-adversarial-general/workflow.md`.
