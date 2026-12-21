This wrapper requires local BMALPH assets under `_bmad/`, which this repository intentionally keeps out of git. If `_bmad/` is missing in a fresh clone or workspace, run `make bmalph-setup` first, or `bmalph upgrade --force` if BMALPH is already installed for this repo (then rerun `make bmalph-setup` to restore the `specs/` planning path defaults).

# BMALPH phase navigator

Navigate the BMAD phases of this repository:

1. Analysis: `/create-brief`, `/brainstorm-project`, `/market-research`.
2. Planning: `/create-prd`, `/create-ux`.
3. Solutioning: `/create-architecture`, `/create-epics-stories`, `/implementation-readiness`.
4. Implementation: `/sprint-planning`, `/create-story`, then `/bmalph-implement` for Ralph.

Report the current phase with `/bmalph-status`, then name the next command of that phase. For the full list of commands run `/bmad-help`, which executes the workflow at `_bmad/core/skills/bmad-help/workflow.md`.
