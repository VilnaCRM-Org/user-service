#!/usr/bin/env bash
set -Eeuo pipefail

# ---------------------------------------------------------------------------
# AI Review Loop — runs AI review agents, applies fixes, verifies with CI.
#
# Instead of embedding raw diffs into prompts (which can exceed context
# windows and strips project context), this script gives agents short
# task-oriented prompts and lets them use their built-in tooling (file
# reads, git, CLAUDE.md awareness) to review the codebase directly.
# ---------------------------------------------------------------------------

# --- Configuration (all overridable via environment) ----------------------

log_dir="${AI_REVIEW_LOG_DIR:-var/ai-review}"
review_prompt_file="${AI_REVIEW_REVIEW_PROMPT:-scripts/ai-review-prompts/review.md}"
fix_prompt_file="${AI_REVIEW_FIX_PROMPT:-scripts/ai-review-prompts/fix.md}"
# NOTE: verify_cmd is evaluated via bash -c. Only set this to trusted values.
verify_cmd="${AI_REVIEW_VERIFY_CMD:-make ci}"
max_iter="${AI_REVIEW_MAX_ITER:-3}"
verify_on_pass="${AI_REVIEW_VERIFY_ON_PASS:-true}"
spec_path="${AI_REVIEW_SPEC_PATH:-}"
manual_evidence="${AI_REVIEW_MANUAL_EVIDENCE:-}"
pr_number="${AI_REVIEW_PR_NUMBER:-}"
score_threshold="${AI_REVIEW_SCORE_THRESHOLD:-5}"
nfr_categories="${AI_REVIEW_NFR_CATEGORIES:-Performance, Usability, Maintainability, Availability, Interoperability, Security, Manageability, Automatability, Dependability}"
quality_dimensions="${AI_REVIEW_QUALITY_DIMENSIONS:-}"
system_quality_attributes="${AI_REVIEW_SYSTEM_QUALITY_ATTRIBUTES:-}"
impact_surfaces="${AI_REVIEW_IMPACT_SURFACES:-}"
impact_context="${AI_REVIEW_IMPACT_CONTEXT:-}"
require_gate_markers="${AI_REVIEW_REQUIRE_GATE_MARKERS:-false}"
require_scorecard_validation="${AI_REVIEW_REQUIRE_SCORECARD_VALIDATION:-${AI_REVIEW_REQUIRE_BMAD_EVIDENCE:-false}}"
require_github_ci_corroboration="${AI_REVIEW_REQUIRE_GITHUB_CI_CORROBORATION:-false}"
required_gate_markers_raw="${AI_REVIEW_REQUIRED_GATE_MARKERS:-FR_NFR_SCORECARD: PASS,NFR_CATALOG_SCORECARD: PASS,MANUAL_TEST_EVIDENCE: PASS,QA_BEST_PRACTICES: PASS,GITHUB_COMPLETION_GATE: PASS,CI_GATE: PASS}"
post_pr_comment="${AI_REVIEW_POST_PR_COMMENT:-false}"
post_github_status="${AI_REVIEW_POST_GITHUB_STATUS:-false}"
review_result_label="${AI_REVIEW_RESULT_LABEL:-AI Review}"
github_status_context="${AI_REVIEW_GITHUB_STATUS_CONTEXT:-$review_result_label}"
github_status_excluded_context="${AI_REVIEW_GITHUB_STATUS_EXCLUDED_CONTEXT:-$github_status_context}"
github_status_target_url="${AI_REVIEW_GITHUB_STATUS_TARGET_URL:-}"
pr_comment_max_lines="${AI_REVIEW_PR_COMMENT_MAX_LINES:-160}"

mkdir -p "$log_dir"

# --- Validate inputs ------------------------------------------------------

for f in "$review_prompt_file" "$fix_prompt_file"; do
  if [[ ! -f "$f" ]]; then
    echo "Prompt file not found: $f" >&2
    exit 1
  fi
done

if [[ ! "$max_iter" =~ ^[0-9]+$ ]]; then
  echo "AI_REVIEW_MAX_ITER must be a non-negative integer, 0=unlimited (got: $max_iter)" >&2
  exit 1
fi

if [[ ! "$score_threshold" =~ ^[1-5]$ ]]; then
  echo "AI_REVIEW_SCORE_THRESHOLD must be an integer from 1 to 5 (got: $score_threshold)" >&2
  exit 1
fi

if [[ ! "$pr_comment_max_lines" =~ ^[1-9][0-9]*$ ]]; then
  echo "AI_REVIEW_PR_COMMENT_MAX_LINES must be a positive integer (got: $pr_comment_max_lines)" >&2
  exit 1
fi

if [[ -n "$spec_path" && ! -e "$spec_path" ]]; then
  echo "AI_REVIEW_SPEC_PATH does not exist: $spec_path" >&2
  exit 1
fi

if [[ -n "$manual_evidence" && ! -e "$manual_evidence" ]]; then
  echo "AI_REVIEW_MANUAL_EVIDENCE does not exist: $manual_evidence" >&2
  exit 1
fi

if [[ "$required_gate_markers_raw" == *"GRAPH_IMPACT_CONTEXT: PASS"* ]]; then
  if [[ -z "$impact_context" ]]; then
    echo "AI_REVIEW_IMPACT_CONTEXT is required when GRAPH_IMPACT_CONTEXT: PASS is required." >&2
    exit 1
  fi
  if [[ ! -r "$impact_context" ]]; then
    echo "AI_REVIEW_IMPACT_CONTEXT is not readable: $impact_context" >&2
    exit 1
  fi
fi

# --- Parse agents ---------------------------------------------------------

agents_raw="${AI_REVIEW_AGENTS:-${AI_REVIEW_AGENT:-codex}}"
IFS=',' read -r -a agents_raw_arr <<< "$agents_raw"

agents=()
for agent in "${agents_raw_arr[@]}"; do
  cleaned="$(echo "$agent" | tr -d '[:space:]')"
  [[ -n "$cleaned" ]] && agents+=("$cleaned")
done

if [[ ${#agents[@]} -eq 0 ]]; then
  echo "No review agents configured. Set AI_REVIEW_AGENT or AI_REVIEW_AGENTS." >&2
  exit 1
fi

fix_agent="${AI_REVIEW_FIX_AGENT:-${agents[0]}}"

# --- CLI configuration ----------------------------------------------------

codex_cmd="${AI_REVIEW_CODEX_CMD:-codex}"
claude_cmd="${AI_REVIEW_CLAUDE_CMD:-claude}"
review_sandbox="${AI_REVIEW_REVIEW_SANDBOX:-read-only}"
fix_sandbox="${AI_REVIEW_FIX_SANDBOX:-workspace-write}"

codex_flags=()
[[ -n "${AI_REVIEW_CODEX_FLAGS:-}" ]] && read -r -a codex_flags <<< "$AI_REVIEW_CODEX_FLAGS"
claude_flags=()
[[ -n "${AI_REVIEW_CLAUDE_FLAGS:-}" ]] && read -r -a claude_flags <<< "$AI_REVIEW_CLAUDE_FLAGS"

agent_env=(
  env
  -u AI_REVIEW_VERIFY_CMD
  -u AI_REVIEW_VERIFY_ON_PASS
  -u AI_REVIEW_REVIEW_PROMPT
  -u AI_REVIEW_FIX_PROMPT
  -u AI_REVIEW_SPEC_PATH
  -u AI_REVIEW_MANUAL_EVIDENCE
  -u AI_REVIEW_PR_NUMBER
  -u AI_REVIEW_SCORE_THRESHOLD
  -u AI_REVIEW_NFR_CATEGORIES
  -u AI_REVIEW_QUALITY_DIMENSIONS
  -u AI_REVIEW_SYSTEM_QUALITY_ATTRIBUTES
  -u AI_REVIEW_IMPACT_SURFACES
  -u AI_REVIEW_IMPACT_CONTEXT
  -u AI_REVIEW_REQUIRE_GATE_MARKERS
  -u AI_REVIEW_REQUIRE_SCORECARD_VALIDATION
  -u AI_REVIEW_REQUIRE_BMAD_EVIDENCE
  -u AI_REVIEW_REQUIRE_GITHUB_CI_CORROBORATION
  -u AI_REVIEW_REQUIRED_GATE_MARKERS
  -u AI_REVIEW_POST_PR_COMMENT
  -u AI_REVIEW_POST_GITHUB_STATUS
  -u AI_REVIEW_RESULT_LABEL
  -u AI_REVIEW_GITHUB_STATUS_CONTEXT
  -u AI_REVIEW_GITHUB_STATUS_EXCLUDED_CONTEXT
  -u AI_REVIEW_GITHUB_STATUS_TARGET_URL
  -u AI_REVIEW_PR_COMMENT_MAX_LINES
  -u AI_REVIEW_BASE_REF
  -u AI_REVIEW_BASE
  -u AI_REVIEW_MAX_ITER
  -u AI_REVIEW_AGENT
  -u AI_REVIEW_AGENTS
  -u AI_REVIEW_FIX_AGENT
  -u AI_REVIEW_LOG_DIR
  -u AI_REVIEW_CLAUDE_USE_BUILTIN_REVIEW
  -u AI_REVIEW_REVIEW_SANDBOX
  -u AI_REVIEW_FIX_SANDBOX
  -u AI_REVIEW_CODEX_CMD
  -u AI_REVIEW_CLAUDE_CMD
  -u AI_REVIEW_CODEX_FLAGS
  -u AI_REVIEW_CLAUDE_FLAGS
  -u BMAD_REVIEW_VERIFY_CMD
  -u BMAD_REVIEW_SPEC_PATH
  -u BMAD_REVIEW_MANUAL_EVIDENCE
  -u BMAD_REVIEW_PR
  -u BMAD_REVIEW_BASE
  -u BMAD_REVIEW_MAX_ITER
  -u BMAD_REVIEW_LOG_DIR
  -u BMAD_REVIEW_AGENTS
  -u BMAD_REVIEW_IMPACT_CONTEXT
  -u BMAD_REVIEW_POST_PR_COMMENT
  -u BMAD_REVIEW_POST_GITHUB_STATUS
  -u BMAD_REVIEW_STATUS_CONTEXT
  -u BMAD_REVIEW_STATUS_EXCLUDED_CONTEXT
)

# --- Agent validation -----------------------------------------------------

ensure_codex_output_last_message() {
  if ! "$codex_cmd" exec --help 2>&1 | grep -q -- '--output-last-message'; then
    echo "Codex CLI is missing --output-last-message; update Codex CLI." >&2
    exit 1
  fi
}

require_command() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "$2 is required but not installed: $1" >&2
    return 1
  fi
}

validate_agent() {
  case "$1" in
    codex)
      require_command "$codex_cmd" "Codex CLI (codex)" || exit 1
      ensure_codex_output_last_message
      ;;
    claude)
      require_command "$claude_cmd" "Claude CLI (claude)" || exit 1
      ;;
    *)
      echo "Unknown agent: $1 (supported: codex, claude)" >&2
      exit 1
      ;;
  esac
}

for agent in "${agents[@]}"; do validate_agent "$agent"; done
validate_agent "$fix_agent"

# --- Base branch detection ------------------------------------------------

base_branch="${AI_REVIEW_BASE:-}"
base_branch_explicit=false
if [[ -n "$base_branch" ]]; then
  base_branch_explicit=true
fi
if [[ -z "$base_branch" ]] && command -v gh >/dev/null 2>&1; then
  base_branch=$(gh pr view --json baseRefName -q .baseRefName 2>/dev/null || true)
fi

if [[ -z "$base_branch" ]]; then
  base_branch="main"
  echo "Warning: Unable to detect PR base branch. Falling back to origin/$base_branch." >&2
fi

review_base=""
fetch_remote=""
fetch_branch=""

if [[ "$base_branch" == */* ]] && git remote get-url "${base_branch%%/*}" >/dev/null 2>&1; then
  fetch_remote="${base_branch%%/*}"
  fetch_branch="${base_branch#*/}"
  review_base="refs/remotes/$base_branch"
elif [[ "$base_branch_explicit" == "true" && "$base_branch" =~ ^HEAD([~^][0-9]*)*$ ]]; then
  review_base="$base_branch"
elif [[ "$base_branch_explicit" == "true" && "$base_branch" == refs/* ]]; then
  review_base="$base_branch"
elif git show-ref --verify --quiet "refs/remotes/origin/$base_branch"; then
  review_base="refs/remotes/origin/$base_branch"
elif git show-ref --verify --quiet "refs/heads/$base_branch"; then
  review_base="refs/heads/$base_branch"
elif git show-ref --verify --quiet "refs/remotes/$base_branch"; then
  review_base="refs/remotes/$base_branch"
elif [[ "$base_branch_explicit" == "true" && "$base_branch" =~ ^[0-9a-fA-F]{7,40}$ ]] \
  && git rev-parse --verify "${base_branch}^{commit}" >/dev/null 2>&1; then
  review_base="$base_branch"
else
  fetch_remote="origin"
  fetch_branch="$base_branch"
  review_base="refs/remotes/origin/$base_branch"
fi

# Ensure the base ref is available locally
if ! git rev-parse --verify "${review_base}^{commit}" >/dev/null 2>&1; then
  if [[ -z "$fetch_remote" && "$review_base" == refs/remotes/* ]]; then
    remote_branch="${review_base#refs/remotes/}"
    fetch_remote="${remote_branch%%/*}"
    fetch_branch="${remote_branch#*/}"
  fi

  if [[ -n "$fetch_remote" && -n "$fetch_branch" ]]; then
    echo "Fetching $fetch_remote/$fetch_branch..." >&2
    git fetch "$fetch_remote" "+refs/heads/$fetch_branch:refs/remotes/$fetch_remote/$fetch_branch" >/dev/null 2>&1 || true
  fi

  if ! git rev-parse --verify "${review_base}^{commit}" >/dev/null 2>&1; then
    echo "Error: Base branch $review_base is not available." >&2
    exit 1
  fi
fi

# --- Prompt builders ------------------------------------------------------
# Prompts use {BASE_REF} as a placeholder. Diffs are NOT embedded — agents
# read the codebase directly using their built-in tools (git, file reads,
# CLAUDE.md awareness), which gives better review quality than raw diffs.

apply_prompt_placeholders() {
  local template="$1"
  local spec_value manual_value pr_value impact_value status_context_value status_excluded_value

  spec_value="${spec_path:-NOT_PROVIDED}"
  manual_value="${manual_evidence:-NOT_PROVIDED}"
  pr_value="${pr_number:-AUTO_DETECT}"
  impact_value="${impact_context:-NOT_PROVIDED}"
  status_context_value="${github_status_context:-NOT_CONFIGURED}"
  status_excluded_value="${github_status_excluded_context:-NOT_CONFIGURED}"

  template="${template//\{BASE_REF\}/$(escape_prompt_replacement "$review_base")}"
  template="${template//\{SPEC_PATH\}/$(escape_prompt_replacement "$spec_value")}"
  template="${template//\{MANUAL_EVIDENCE\}/$(escape_prompt_replacement "$manual_value")}"
  template="${template//\{PR_NUMBER\}/$(escape_prompt_replacement "$pr_value")}"
  template="${template//\{SCORE_THRESHOLD\}/$(escape_prompt_replacement "$score_threshold")}"
  template="${template//\{NFR_CATEGORIES\}/$(escape_prompt_replacement "$nfr_categories")}"
  template="${template//\{QUALITY_DIMENSIONS\}/$(escape_prompt_replacement "$quality_dimensions")}"
  template="${template//\{SYSTEM_QUALITY_ATTRIBUTES\}/$(escape_prompt_replacement "$system_quality_attributes")}"
  template="${template//\{IMPACT_SURFACES\}/$(escape_prompt_replacement "$impact_surfaces")}"
  template="${template//\{IMPACT_CONTEXT\}/$(escape_prompt_replacement "$impact_value")}"
  template="${template//\{STATUS_CONTEXT\}/$(escape_prompt_replacement "$status_context_value")}"
  template="${template//\{STATUS_EXCLUDED_CONTEXT\}/$(escape_prompt_replacement "$status_excluded_value")}"
  printf "%s\n" "$template"
}

escape_prompt_replacement() {
  local value="$1"

  value="${value//\\/\\\\}"
  value="${value//&/\\&}"
  printf "%s" "$value"
}

is_enabled() {
  case "$(printf "%s" "${1:-}" | tr '[:upper:]' '[:lower:]')" in
    true|1|yes|on) return 0 ;;
    *) return 1 ;;
  esac
}

jq_string_escape() {
  local value="$1"

  value="${value//\\/\\\\}"
  value="${value//\"/\\\"}"
  printf "%s" "$value"
}

github_checks_summary_jq() {
  local escaped_context

  if [[ -n "$github_status_excluded_context" ]]; then
    escaped_context="$(jq_string_escape "$github_status_excluded_context")"
    printf '[([.[] | select(.name != "%s")] | length), ([.[] | select(.name != "%s" and .bucket != "pass") | .name] | join(","))] | map(if . == null then "" else tostring end) | join("\u001f")' \
      "$escaped_context" \
      "$escaped_context"
    return
  fi

  printf '[length, ([.[] | select(.bucket != "pass") | .name] | join(","))] | map(if . == null then "" else tostring end) | join("\u001f")'
}

github_pr_state_jq() {
  printf '[.number, .isDraft, .reviewDecision, .mergeStateStatus, .mergeable, .url, .headRefOid] | map(if . == null then "" else tostring end) | join("\u001f")'
}

require_github_pr_mergeable_for_pass() {
  local merge_state_status="$1"
  local mergeable="$2"
  local context="$3"

  if [[ -z "$merge_state_status" || -z "$mergeable" ]]; then
    echo "Warning: GitHub PR mergeability state is incomplete for $context." >&2
    return 1
  fi

  case "$merge_state_status" in
    DIRTY|UNKNOWN)
      echo "Warning: GitHub PR mergeStateStatus blocks $context: $merge_state_status." >&2
      return 1
      ;;
  esac

  case "$mergeable" in
    CONFLICTING|UNKNOWN)
      echo "Warning: GitHub PR mergeable state blocks $context: $mergeable." >&2
      return 1
      ;;
  esac
}

require_clean_worktree_for_github_pass() {
  local worktree_status

  if ! worktree_status="$(git status --porcelain --untracked-files=all --ignore-submodules=none 2>/dev/null)"; then
    echo "Warning: Unable to inspect local worktree before BMAD GitHub PASS corroboration or publishing." >&2
    return 1
  fi

  if [[ -n "$worktree_status" ]]; then
    echo "Warning: Local worktree has uncommitted content; commit and push fixes before BMAD GitHub PASS corroboration or publishing." >&2
    return 1
  fi

  return 0
}

build_review_prompt() {
  local template
  template="$(cat "$review_prompt_file")"
  apply_prompt_placeholders "$template"
}

build_fix_prompt() {
  local review_log="$1"
  local ci_log="${2:-}"
  local template
  template="$(cat "$fix_prompt_file")"
  template="$(apply_prompt_placeholders "$template")"
  printf "%s\n\nREVIEW_OUTPUT:\n%s\n" "$template" "$(cat "$review_log")"
  if [[ -n "$ci_log" && -f "$ci_log" ]]; then
    printf "\nCI_OUTPUT:\n%s\n" "$(cat "$ci_log")"
  fi
}

# --- Status parsing -------------------------------------------------------
# For gated reviews, requires the first line to match exactly. For generic
# reviews, scans the first 10 lines and strips markdown fences/whitespace.
# Returns PASS, FAIL, or UNKNOWN. The caller decides how to handle UNKNOWN.

parse_status_line() {
  local file="$1"
  local line

  if is_enabled "$require_gate_markers"; then
    if ! IFS= read -r line < "$file" && [[ -z "$line" ]]; then
      echo "UNKNOWN"
      return
    fi
    line="${line%$'\r'}"
    case "$line" in
      "STATUS: PASS") echo "PASS"; return ;;
      "STATUS: FAIL") echo "FAIL"; return ;;
    esac
    echo "UNKNOWN"
    return
  fi

  while IFS= read -r line || [[ -n "$line" ]]; do
    line="$(echo "$line" | sed 's/^[[:space:]`#*-]*//' | tr -d '\r')"
    case "$line" in
      "STATUS: PASS"*) echo "PASS"; return ;;
      "STATUS: FAIL"*) echo "FAIL"; return ;;
    esac
  done < <(head -n 10 "$file")
  echo "UNKNOWN"
}

review_has_only_pending_remote_markers() {
  local file="$1"
  local normalized_output

  normalized_output="$(tr -d '\r' < "$file")"

  if ! grep -Eq -- '^(CI_COVERAGE: PENDING_REMOTE|GITHUB_COMPLETION_GATE: PENDING_REMOTE_CI)$' <<< "$normalized_output"; then
    return 1
  fi

  if grep -Eq -- '^([A-Z0-9]+_)+[A-Z0-9]+: (FAIL|MISSING)$' <<< "$normalized_output"; then
    return 1
  fi

  return 0
}

review_pass_has_zero_issues_line() {
  local file="$1"
  local second_line

  second_line="$(sed -n '2p' "$file")"
  second_line="${second_line%$'\r'}"

  if [[ "$second_line" != "0 issues." ]]; then
    echo "Warning: PASS output second line must be exactly: 0 issues." >&2
    return 1
  fi

  return 0
}

normalize_issues_content_line() {
  local line="$1"

  printf "%s" "$line" \
    | sed 's/\r$//;s/^[[:space:]]*//;s/[[:space:]]*$//'
}

review_pass_has_empty_issues_section() {
  local file="$1"
  local section_content line normalized
  local is_heading=true

  section_content="$(review_section_content "$file" "Issues")"
  [[ -z "$section_content" ]] && return 0

  while IFS= read -r line || [[ -n "$line" ]]; do
    if [[ "$is_heading" == "true" ]]; then
      is_heading=false
      line="$(printf "%s" "$line" | sed 's/\r$//;s/^[[:space:]]*//;s/[[:space:]]*$//;s/^#+[[:space:]]*//;s/^\*\*//;s/^Issues:\*\*[[:space:]]*//;s/^Issues:[[:space:]]*//;s/\*\*[[:space:]]*$//')"
    fi

    normalized="$(normalize_issues_content_line "$line")"
    [[ -z "$normalized" ]] && continue

    echo "Warning: PASS output Issues section must be empty." >&2
    return 1
  done <<< "$section_content"

  return 0
}

normalize_required_fixes_content_line() {
  local line="$1"

  printf "%s" "$line" \
    | sed 's/\r$//;s/^[[:space:]]*//;s/[[:space:]]*$//;s/^[-*][[:space:]]*//;s/[[:space:]]*$//'
}

review_required_fixes_are_empty() {
  local file="$1"
  local section_content line normalized
  local is_heading=true

  section_content="$(review_section_content "$file" "Required Fixes")"
  [[ -z "$section_content" ]] && return 0

  while IFS= read -r line || [[ -n "$line" ]]; do
    if [[ "$is_heading" == "true" ]]; then
      is_heading=false
      line="$(printf "%s" "$line" | sed 's/\r$//;s/^[[:space:]]*//;s/[[:space:]]*$//;s/^#+[[:space:]]*//;s/^\*\*//;s/^Required Fixes:\*\*[[:space:]]*//;s/^Required Fixes:[[:space:]]*//;s/\*\*[[:space:]]*$//')"
    fi

    normalized="$(normalize_required_fixes_content_line "$line")"
    [[ -z "$normalized" ]] && continue

    case "$normalized" in
      None|None.|none|none.) continue ;;
    esac

    echo "Warning: PASS output Required Fixes section must be empty or None." >&2
    return 1
  done <<< "$section_content"

  return 0
}

review_has_required_gate_markers() {
  local file="$1"
  local marker normalized_output
  IFS=',' read -r -a required_gate_markers <<< "$required_gate_markers_raw"
  normalized_output="$(tr -d '\r' < "$file")"

  for marker in "${required_gate_markers[@]}"; do
    marker="$(echo "$marker" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
    [[ -z "$marker" ]] && continue
    if ! grep -Fxq -- "$marker" <<< "$normalized_output"; then
      echo "Warning: PASS output is missing required gate marker: $marker" >&2
      return 1
    fi
  done

  return 0
}

review_section_content() {
  local file="$1"
  local section="$2"

  awk -v section="$section" '
    {
      line = $0
      sub(/\r$/, "", line)
      heading = line
      sub(/^[[:space:]]*\*\*/, "", heading)
      sub(/\*\*[[:space:]]*$/, "", heading)
    }
    heading ~ "^(#+[[:space:]]*)?" section ":" { in_section = 1; print; next }
    in_section && heading ~ /^(#+[[:space:]]*)?(Requirement Scorecard|NFR Catalog Scorecard|Expanded Quality Scorecard|System Quality Attributes Scorecard|Whole-Codebase Impact Analysis|Graph Impact Context|Test Case Matrix|Automated Test And CI Coverage|Flaky Test Risk|Manual Test Evidence|QA Verification|GitHub Completion Gate|CI Gate|Issues|Required Fixes):/ { exit }
    in_section { print }
  ' "$file"
}

review_section_has_score() {
  local file="$1"
  local section="$2"
  local threshold_regex="$3"
  local section_content

  section_content="$(review_section_content "$file" "$section")"
  grep -Eq -- "$threshold_regex" <<< "$section_content"
}

review_section_has_text_with_score() {
  local file="$1"
  local section="$2"
  local text="$3"
  local threshold_regex="$4"

  review_section_content "$file" "$section" \
    | awk -v category="$text" -v threshold_regex="$threshold_regex" '
      function trim(value) {
        gsub(/^[[:space:]]+|[[:space:]]+$/, "", value)
        return value
      }

      function split_gfm_table_row(row, output, i, char, cell, count, row_length) {
        row = trim(row)
        if (substr(row, 1, 1) == "|") {
          row = substr(row, 2)
        }
        row_length = length(row)
        if (row_length > 0 && substr(row, row_length, 1) == "|" && (row_length == 1 || substr(row, row_length - 1, 1) != "\\")) {
          row = substr(row, 1, row_length - 1)
        }

        count = 1
        cell = ""
        row_length = length(row)
        for (i = 1; i <= row_length; i++) {
          char = substr(row, i, 1)
          if (char == "|" && (i == 1 || substr(row, i - 1, 1) != "\\")) {
            output[count] = trim(cell)
            count++
            cell = ""
          } else if (char == "|" && i > 1 && substr(row, i - 1, 1) == "\\") {
            cell = substr(cell, 1, length(cell) - 1) "|"
          } else {
            cell = cell char
          }
        }
        output[count] = trim(cell)
        return count
      }

      {
        line = $0
        sub(/\r$/, "", line)
        normalized = line
        sub(/^[[:space:]]*/, "", normalized)
        sub(/^[-*][[:space:]]*/, "", normalized)
        if (index(normalized, category ":") == 1 && line ~ threshold_regex) {
          found = 1
        }

        if (normalized ~ /\|/) {
          for (i = 1; i <= last_cell_count; i++) {
            delete cells[i]
          }
          cell_count = split_gfm_table_row(normalized, cells)
          last_cell_count = cell_count
          first_cell = cells[1]
          header = tolower(first_cell)
          if (header == "category" || header == "dimension" || header == "attribute" || header == "surface" || header == "requirement" || header == "checkpoint" || header == "area") {
            score_col = 0
            for (i = 1; i <= cell_count; i++) {
              if (tolower(cells[i]) == "score") {
                score_col = i
              }
            }
          } else if (first_cell == category && score_col > 0 && score_col <= cell_count && cells[score_col] ~ threshold_regex) {
            found = 1
          }
        }
      }
      END { exit found ? 0 : 1 }
    '
}

review_has_graph_impact_context_evidence() {
  local file="$1"
  local section

  section="$(review_section_content "$file" "Graph Impact Context")"
  if ! grep -Eiq -- 'Graphify|codebase-memory|Deptrac|CodeQL|SCIP|local relationship|relationship graph|wrapper-generated' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks graph provider or graph artifact evidence." >&2
    return 1
  fi
  if ! grep -Eiq -- 'artifact|path|context|graph\.json|codebase-graph-impact-context|BMAD_REVIEW_IMPACT_CONTEXT' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks graph artifact path evidence." >&2
    return 1
  fi
  if ! grep -Eiq -- 'edge|relationship|caller|callee|reference|direct symbol' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks changed-file relationship edge evidence." >&2
    return 1
  fi
  if ! grep -Eiq -- 'validated|inspected|source file|source files|source validation' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks source-file validation evidence for graph impact context." >&2
    return 1
  fi

  return 0
}

review_has_whole_codebase_graph_evidence() {
  local file="$1"
  local section impact_context_name

  section="$(review_section_content "$file" "Whole-Codebase Impact Analysis")"
  impact_context_name="$(basename "$impact_context")"

  if grep -Fq -- "$impact_context" <<< "$section"; then
    return 0
  fi
  if [[ -n "$impact_context_name" && "$impact_context_name" != "." ]] \
    && grep -Fq -- "$impact_context_name" <<< "$section"; then
    return 0
  fi
  if grep -Eiq -- 'Graphify|codebase-memory|Deptrac|CodeQL|SCIP|local relationship|relationship graph|wrapper-generated|graph artifact|graph context|relationship edge|direct symbol|caller|callee|reference edge' <<< "$section"; then
    return 0
  fi

  echo "Warning: BMAD PASS output does not use graph or relationship evidence in Whole-Codebase Impact Analysis." >&2
  return 1
}

review_has_test_case_matrix_evidence() {
  local file="$1"
  local section

  section="$(review_section_content "$file" "Test Case Matrix")"
  if ! grep -Eiq -- 'positive|happy[ -]?path|success' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks positive test-case evidence in Test Case Matrix." >&2
    return 1
  fi
  if ! grep -Eiq -- 'negative|failure|invalid|unauthorized|forbidden|error' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks negative test-case evidence in Test Case Matrix." >&2
    return 1
  fi
  if ! grep -Eiq -- 'edge|boundary|race|timeout|empty|null|limit|expiry|concurrency' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks edge-case evidence in Test Case Matrix." >&2
    return 1
  fi
  if ! grep -Eiq -- 'FR|functional requirement|NFR|non-functional requirement|quality' <<< "$section"; then
    echo "Warning: BMAD PASS output does not map test cases to FR/NFR requirements." >&2
    return 1
  fi
  if ! grep -Eiq -- 'every|each|all' <<< "$section"; then
    echo "Warning: BMAD PASS output does not claim full per-requirement test-case coverage." >&2
    return 1
  fi
  if ! grep -Eiq -- 'automated|unit|integration|e2e|end-to-end|behat|phpunit|ci|manual' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks test evidence mapping in Test Case Matrix." >&2
    return 1
  fi
  if ! grep -Eiq -- 'missing|gap|uncovered|required fix|none' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks explicit missing-test/gap assessment in Test Case Matrix." >&2
    return 1
  fi

  return 0
}

review_has_auto_test_coverage_evidence() {
  local file="$1"
  local section

  section="$(review_section_content "$file" "Automated Test And CI Coverage")"
  if ! grep -Eiq -- 'automated|unit|integration|e2e|end-to-end|behat|phpunit|k6|schemathesis|infection|ci' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks automated test or CI evidence." >&2
    return 1
  fi
  if ! grep -Eiq -- 'FR|functional requirement|NFR|non-functional requirement|quality|acceptance' <<< "$section"; then
    echo "Warning: BMAD PASS output does not map automated coverage to FR/NFR requirements." >&2
    return 1
  fi
  if ! grep -Eiq -- 'every|each|all|repeatable' <<< "$section"; then
    echo "Warning: BMAD PASS output does not claim full repeatable automated coverage mapping." >&2
    return 1
  fi
  if ! grep -Eiq -- 'covered|coverage|verified|gap|missing|required fix' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks explicit automated coverage/gap assessment." >&2
    return 1
  fi
  if ! grep -Eiq -- 'github|workflow|check|pipeline|rollup|required' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks CI check mapping for automated coverage." >&2
    return 1
  fi

  return 0
}

review_has_flaky_test_evidence() {
  local file="$1"
  local section

  section="$(review_section_content "$file" "Flaky Test Risk")"
  if ! grep -Eiq -- 'flaky|flake|nondeterministic|deterministic|race|timeout|sleep|random|clock|parallel|retry|order' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks flaky-test risk analysis." >&2
    return 1
  fi
  if ! grep -Eiq -- 'evidence|mitigat|risk|source|test|ci|command' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks flaky-test evidence or mitigation." >&2
    return 1
  fi
  if ! grep -Eiq -- 'changed|impacted|existing|fixture|environment|dependency|clock|random|parallel|order|external|timeout|retry|sleep|race' <<< "$section"; then
    echo "Warning: BMAD PASS output lacks concrete flaky-test risk sources inspected." >&2
    return 1
  fi

  return 0
}

score_at_or_above_threshold_regex() {
  local scores=() score joined

  for ((score = score_threshold; score <= 5; score++)); do
    scores+=("$score")
  done

  local IFS='|'
  joined="${scores[*]}"
  echo "(^|[^0-9/])(${joined})/5([^0-9/]|$)"
}

review_has_scorecard_evidence() {
  local file="$1"
  local evidence_marker section score below_threshold_regex threshold_regex nfr_category quality_dimension system_quality_attribute impact_surface
  local normalized_output github_completion_marker_found=false
  local human_approval_marker_contract="GITHUB_HUMAN_APPROVAL_STATE: <APPROVED|REVIEW_REQUIRED|CHANGES_REQUESTED|UNKNOWN>"
  local human_approval_marker_regex='^GITHUB_HUMAN_APPROVAL_STATE: (APPROVED|REVIEW_REQUIRED|CHANGES_REQUESTED|UNKNOWN)$'
  local score_sections=(
    "Requirement Scorecard"
    "NFR Catalog Scorecard"
    "Manual Test Evidence"
    "QA Verification"
    "GitHub Completion Gate"
    "CI Gate"
  )
  local nfr_category_arr=()
  local quality_dimension_arr=()
  local system_quality_attribute_arr=()
  local impact_surface_arr=()

  [[ -n "$quality_dimensions" ]] && score_sections+=("Expanded Quality Scorecard")
  [[ -n "$system_quality_attributes" ]] && score_sections+=("System Quality Attributes Scorecard")
  [[ -n "$impact_surfaces" ]] && score_sections+=("Whole-Codebase Impact Analysis")
  [[ "$required_gate_markers_raw" == *"GRAPH_IMPACT_CONTEXT: PASS"* ]] && score_sections+=("Graph Impact Context")
  [[ "$required_gate_markers_raw" == *"TEST_CASE_MATRIX: PASS"* ]] && score_sections+=("Test Case Matrix")
  [[ "$required_gate_markers_raw" == *"AUTO_TEST_COVERAGE: PASS"* ]] && score_sections+=("Automated Test And CI Coverage")
  [[ "$required_gate_markers_raw" == *"FLAKY_TEST_RISK: PASS"* ]] && score_sections+=("Flaky Test Risk")

  local evidence_markers=(
    "FR_NFR_MIN_SCORE: ${score_threshold}/5" \
    "NFR_CATALOG_MIN_SCORE: ${score_threshold}/5" \
    "CI_CHECK_ROLLUP: PASSING"
  )

  [[ -n "$quality_dimensions" ]] && evidence_markers+=("EXPANDED_QUALITY_MIN_SCORE: ${score_threshold}/5")
  [[ -n "$system_quality_attributes" ]] && evidence_markers+=("SYSTEM_QUALITY_ATTRIBUTES_MIN_SCORE: ${score_threshold}/5")
  [[ -n "$impact_surfaces" ]] && evidence_markers+=("IMPACT_ANALYSIS_MIN_SCORE: ${score_threshold}/5")
  [[ "$required_gate_markers_raw" == *"TEST_CASE_MATRIX: PASS"* ]] && evidence_markers+=("TEST_CASE_COVERAGE_MIN_SCORE: ${score_threshold}/5")
  [[ "$required_gate_markers_raw" == *"AUTO_TEST_COVERAGE: PASS"* ]] && evidence_markers+=("AUTO_TEST_COVERAGE_MIN_SCORE: ${score_threshold}/5")
  [[ "$required_gate_markers_raw" == *"FLAKY_TEST_RISK: PASS"* ]] && evidence_markers+=("FLAKY_TEST_RISK_MIN_SCORE: ${score_threshold}/5")

  normalized_output="$(tr -d '\r' < "$file")"
  for evidence_marker in "${evidence_markers[@]}"; do
    if ! grep -Fxq -- "$evidence_marker" <<< "$normalized_output"; then
      echo "Warning: BMAD PASS output is missing required evidence marker: $evidence_marker" >&2
      return 1
    fi
  done
  if grep -Fxq -- "GITHUB_COMPLETION_STATE: PASSING" <<< "$normalized_output" \
    || grep -Fxq -- "GITHUB_COMPLETION_STATE: APPROVED" <<< "$normalized_output"; then
    github_completion_marker_found=true
  fi
  if [[ "$github_completion_marker_found" != "true" ]]; then
    echo "Warning: BMAD PASS output is missing required evidence marker: GITHUB_COMPLETION_STATE: PASSING" >&2
    return 1
  fi
  if ! grep -Eq -- "$human_approval_marker_regex" <<< "$normalized_output"; then
    echo "Warning: BMAD PASS output is missing required evidence marker: $human_approval_marker_contract" >&2
    return 1
  fi

  local required_sections=(
    "Requirement Scorecard:" \
    "NFR Catalog Scorecard:" \
    "Manual Test Evidence:" \
    "QA Verification:" \
    "GitHub Completion Gate:" \
    "CI Gate:"
  )

  [[ -n "$quality_dimensions" ]] && required_sections+=("Expanded Quality Scorecard:")
  [[ -n "$system_quality_attributes" ]] && required_sections+=("System Quality Attributes Scorecard:")
  [[ -n "$impact_surfaces" ]] && required_sections+=("Whole-Codebase Impact Analysis:")
  [[ "$required_gate_markers_raw" == *"GRAPH_IMPACT_CONTEXT: PASS"* ]] && required_sections+=("Graph Impact Context:")
  [[ "$required_gate_markers_raw" == *"TEST_CASE_MATRIX: PASS"* ]] && required_sections+=("Test Case Matrix:")
  [[ "$required_gate_markers_raw" == *"AUTO_TEST_COVERAGE: PASS"* ]] && required_sections+=("Automated Test And CI Coverage:")
  [[ "$required_gate_markers_raw" == *"FLAKY_TEST_RISK: PASS"* ]] && required_sections+=("Flaky Test Risk:")

  for section in "${required_sections[@]}"; do
    if ! grep -Fq -- "$section" "$file"; then
      echo "Warning: BMAD PASS output is missing required section: $section" >&2
      return 1
    fi
  done

  for section in "${score_sections[@]}"; do
    for ((score = 0; score < score_threshold; score++)); do
      below_threshold_regex="(^|[^0-9/])${score}/5([^0-9/]|$)"
      if review_section_has_score "$file" "$section" "$below_threshold_regex"; then
        echo "Warning: BMAD PASS output contains a score below ${score_threshold}/5 in $section." >&2
        return 1
      fi
    done
  done

  threshold_regex="$(score_at_or_above_threshold_regex)"
  for section in "${score_sections[@]}"; do
    if ! review_section_has_score "$file" "$section" "$threshold_regex"; then
      echo "Warning: BMAD PASS output lacks ${score_threshold}/5 evidence in $section." >&2
      return 1
    fi
  done

  IFS=',' read -r -a nfr_category_arr <<< "$nfr_categories"
  for nfr_category in "${nfr_category_arr[@]}"; do
    nfr_category="$(echo "$nfr_category" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
    [[ -z "$nfr_category" ]] && continue
    if ! review_section_has_text_with_score "$file" "NFR Catalog Scorecard" "$nfr_category" "$threshold_regex"; then
      echo "Warning: BMAD PASS output lacks ${score_threshold}/5 evidence for NFR category: $nfr_category." >&2
      return 1
    fi
  done

  if [[ -n "$quality_dimensions" ]]; then
    IFS=',' read -r -a quality_dimension_arr <<< "$quality_dimensions"
    for quality_dimension in "${quality_dimension_arr[@]}"; do
      quality_dimension="$(echo "$quality_dimension" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
      [[ -z "$quality_dimension" ]] && continue
      if ! review_section_has_text_with_score "$file" "Expanded Quality Scorecard" "$quality_dimension" "$threshold_regex"; then
        echo "Warning: BMAD PASS output lacks ${score_threshold}/5 evidence for expanded quality dimension: $quality_dimension." >&2
        return 1
      fi
    done
  fi

  if [[ -n "$system_quality_attributes" ]]; then
    IFS=',' read -r -a system_quality_attribute_arr <<< "$system_quality_attributes"
    for system_quality_attribute in "${system_quality_attribute_arr[@]}"; do
      system_quality_attribute="$(echo "$system_quality_attribute" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
      [[ -z "$system_quality_attribute" ]] && continue
      if ! review_section_has_text_with_score "$file" "System Quality Attributes Scorecard" "$system_quality_attribute" "$threshold_regex"; then
        echo "Warning: BMAD PASS output lacks ${score_threshold}/5 evidence for system quality attribute: $system_quality_attribute." >&2
        return 1
      fi
    done
  fi

  if [[ -n "$impact_surfaces" ]]; then
    IFS=',' read -r -a impact_surface_arr <<< "$impact_surfaces"
    for impact_surface in "${impact_surface_arr[@]}"; do
      impact_surface="$(echo "$impact_surface" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
      [[ -z "$impact_surface" ]] && continue
      if ! review_section_has_text_with_score "$file" "Whole-Codebase Impact Analysis" "$impact_surface" "$threshold_regex"; then
        echo "Warning: BMAD PASS output lacks ${score_threshold}/5 evidence for impact surface: $impact_surface." >&2
        return 1
      fi
    done
  fi

  if [[ "$required_gate_markers_raw" == *"GRAPH_IMPACT_CONTEXT: PASS"* ]] \
    && ! review_has_graph_impact_context_evidence "$file"; then
    return 1
  fi
  if [[ "$required_gate_markers_raw" == *"GRAPH_IMPACT_CONTEXT: PASS"* ]] \
    && ! review_has_whole_codebase_graph_evidence "$file"; then
    return 1
  fi
  if [[ "$required_gate_markers_raw" == *"TEST_CASE_MATRIX: PASS"* ]] \
    && ! review_has_test_case_matrix_evidence "$file"; then
    return 1
  fi
  if [[ "$required_gate_markers_raw" == *"AUTO_TEST_COVERAGE: PASS"* ]] \
    && ! review_has_auto_test_coverage_evidence "$file"; then
    return 1
  fi
  if [[ "$required_gate_markers_raw" == *"FLAKY_TEST_RISK: PASS"* ]] \
    && ! review_has_flaky_test_evidence "$file"; then
    return 1
  fi

  return 0
}

review_has_github_ci_corroboration() {
  local pr_view_cmd=(gh pr view)
  local pr_checks_cmd=(gh pr checks)
  local pr_summary check_summary is_draft review_decision merge_state_status mergeable check_count check_blockers
  local required_checks_error_file required_checks_error
  local pr_number_detected pr_url pr_head_oid local_head_oid
  local owner repo pr_path unresolved_threads query page_summary page_unresolved has_next cursor
  local checks_summary_jq

  if ! command -v gh >/dev/null 2>&1; then
    echo "Warning: GitHub CI corroboration requires gh CLI." >&2
    return 1
  fi

  require_clean_worktree_for_github_pass || return 1

  if [[ -n "$pr_number" ]]; then
    pr_view_cmd+=("$pr_number")
    pr_checks_cmd+=("$pr_number")
  fi

  if ! pr_summary="$("${pr_view_cmd[@]}" \
    --json number,isDraft,reviewDecision,mergeStateStatus,mergeable,url,headRefOid \
    --jq "$(github_pr_state_jq)" 2>/dev/null)"; then
    echo "Warning: Unable to query GitHub PR state for BMAD gate." >&2
    return 1
  fi

  IFS=$'\037' read -r pr_number_detected is_draft review_decision merge_state_status mergeable pr_url pr_head_oid <<< "$pr_summary"

  if [[ -z "$pr_number_detected" || -z "$pr_url" || -z "$pr_head_oid" ]]; then
    echo "Warning: GitHub PR state is incomplete for BMAD gate." >&2
    return 1
  fi
  if ! local_head_oid="$(git rev-parse HEAD 2>/dev/null)"; then
    echo "Warning: Unable to resolve local HEAD for BMAD gate." >&2
    return 1
  fi
  if [[ "$local_head_oid" != "$pr_head_oid" ]]; then
    echo "Warning: GitHub PR head $pr_head_oid does not match local HEAD $local_head_oid." >&2
    return 1
  fi
  if [[ "$is_draft" == "true" ]]; then
    echo "Warning: GitHub PR is still draft." >&2
    return 1
  fi
  if [[ "$review_decision" == "CHANGES_REQUESTED" ]]; then
    echo "Warning: GitHub review decision has requested changes: ${review_decision:-UNKNOWN}" >&2
    return 1
  fi
  require_github_pr_mergeable_for_pass "$merge_state_status" "$mergeable" "BMAD gate" || return 1

  checks_summary_jq="$(github_checks_summary_jq)"
  required_checks_error_file="$(mktemp "${log_dir%/}/required-checks.XXXXXX")"

  if check_summary="$("${pr_checks_cmd[@]}" \
    --required \
    --json name,bucket \
    --jq "$checks_summary_jq" 2>"$required_checks_error_file")"; then
    rm -f "$required_checks_error_file"
    IFS=$'\037' read -r check_count check_blockers <<< "$check_summary"
  elif required_checks_error="$(cat "$required_checks_error_file" 2>/dev/null)" \
    && grep -Fqi -- "no required checks reported" <<< "$required_checks_error"; then
    rm -f "$required_checks_error_file"
    check_count=0
    check_blockers=""
  else
    rm -f "$required_checks_error_file"
    echo "Warning: Unable to query GitHub required PR checks for BMAD gate." >&2
    return 1
  fi

  if [[ "$check_count" =~ ^[0-9]+$ ]] && ((check_count > 0)); then
    if [[ -n "$check_blockers" ]]; then
      echo "Warning: GitHub required PR checks are not fully passing: $check_blockers" >&2
      return 1
    fi
  elif ! [[ "$check_count" =~ ^[0-9]+$ ]]; then
    echo "Warning: GitHub required PR check rollup is invalid." >&2
    return 1
  elif check_summary="$("${pr_checks_cmd[@]}" \
    --json name,bucket \
    --jq "$checks_summary_jq" 2>/dev/null)"; then
    IFS=$'\037' read -r check_count check_blockers <<< "$check_summary"
    if ! [[ "$check_count" =~ ^[0-9]+$ ]] || ((check_count == 0)); then
      echo "Warning: GitHub PR check rollup is empty." >&2
      return 1
    fi
    if [[ -n "$check_blockers" ]]; then
      echo "Warning: GitHub PR checks are not fully passing: $check_blockers" >&2
      return 1
    fi
  else
    echo "Warning: Unable to query GitHub PR checks for BMAD gate." >&2
    return 1
  fi

  pr_path="${pr_url#*://}"
  pr_path="${pr_path#*/}"
  owner="${pr_path%%/*}"
  pr_path="${pr_path#*/}"
  repo="${pr_path%%/*}"
  if [[ -z "$owner" || -z "$repo" || "$owner" == "$pr_url" || "$repo" == "$pr_url" ]]; then
    echo "Warning: Unable to parse GitHub repository from PR URL: $pr_url" >&2
    return 1
  fi

  unresolved_threads=0
  cursor=""
  while :; do
    if [[ -n "$cursor" ]]; then
      query="query(\$owner:String!, \$repo:String!, \$number:Int!, \$cursor:String!) { repository(owner:\$owner, name:\$repo) { pullRequest(number:\$number) { reviewThreads(first:100, after:\$cursor) { pageInfo { hasNextPage endCursor } nodes { isResolved isOutdated } } } } }"
      if ! page_summary="$(gh api graphql \
        -f query="$query" \
        -f owner="$owner" \
        -f repo="$repo" \
        -F number="$pr_number_detected" \
        -f cursor="$cursor" \
        --jq '[([.data.repository.pullRequest.reviewThreads.nodes[]? | select(.isResolved == false and .isOutdated != true)] | length), (.data.repository.pullRequest.reviewThreads.pageInfo.hasNextPage | tostring), (.data.repository.pullRequest.reviewThreads.pageInfo.endCursor // "")] | map(if . == null then "" else tostring end) | join("\u001f")' 2>/dev/null)"; then
        echo "Warning: Unable to query GitHub review threads for BMAD gate." >&2
        return 1
      fi
    else
      query="query(\$owner:String!, \$repo:String!, \$number:Int!) { repository(owner:\$owner, name:\$repo) { pullRequest(number:\$number) { reviewThreads(first:100) { pageInfo { hasNextPage endCursor } nodes { isResolved isOutdated } } } } }"
      if ! page_summary="$(gh api graphql \
        -f query="$query" \
        -f owner="$owner" \
        -f repo="$repo" \
        -F number="$pr_number_detected" \
        --jq '[([.data.repository.pullRequest.reviewThreads.nodes[]? | select(.isResolved == false and .isOutdated != true)] | length), (.data.repository.pullRequest.reviewThreads.pageInfo.hasNextPage | tostring), (.data.repository.pullRequest.reviewThreads.pageInfo.endCursor // "")] | map(if . == null then "" else tostring end) | join("\u001f")' 2>/dev/null)"; then
        echo "Warning: Unable to query GitHub review threads for BMAD gate." >&2
        return 1
      fi
    fi

    IFS=$'\037' read -r page_unresolved has_next cursor <<< "$page_summary"
    unresolved_threads=$((unresolved_threads + page_unresolved))

    if [[ "$has_next" != "true" ]]; then
      break
    fi
    if [[ -z "$cursor" ]]; then
      echo "Warning: GitHub review threads pagination did not return a cursor." >&2
      return 1
    fi
  done

  if [[ "$unresolved_threads" != "0" ]]; then
    echo "Warning: GitHub PR has unresolved review threads: $unresolved_threads" >&2
    return 1
  fi

  return 0
}

review_has_github_preflight_context() {
  local pr_view_cmd=(gh pr view)
  local pr_summary pr_number_detected is_draft _review_decision _merge_state_status _mergeable pr_url pr_head_oid local_head_oid

  if ! command -v gh >/dev/null 2>&1; then
    echo "Warning: GitHub preflight requires gh CLI." >&2
    return 1
  fi

  if [[ -n "$pr_number" ]]; then
    pr_view_cmd+=("$pr_number")
  fi

  if ! pr_summary="$("${pr_view_cmd[@]}" \
    --json number,isDraft,reviewDecision,mergeStateStatus,mergeable,url,headRefOid \
    --jq "$(github_pr_state_jq)" 2>/dev/null)"; then
    echo "Warning: Unable to query GitHub PR state for BMAD preflight." >&2
    return 1
  fi

  IFS=$'\037' read -r pr_number_detected is_draft _review_decision _merge_state_status _mergeable pr_url pr_head_oid <<< "$pr_summary"

  if [[ -z "$pr_number_detected" || -z "$pr_url" || -z "$pr_head_oid" ]]; then
    echo "Warning: GitHub PR state is incomplete for BMAD preflight." >&2
    return 1
  fi
  if ! local_head_oid="$(git rev-parse HEAD 2>/dev/null)"; then
    echo "Warning: Unable to resolve local HEAD for BMAD preflight." >&2
    return 1
  fi
  if [[ "$local_head_oid" != "$pr_head_oid" ]]; then
    echo "Warning: GitHub PR head $pr_head_oid does not match local HEAD $local_head_oid." >&2
    return 1
  fi
  if [[ "$is_draft" == "true" ]]; then
    echo "Info: GitHub PR is draft; final BMAD PASS still requires a ready PR." >&2
  fi

  return 0
}

run_verify() {
  local output_file="$1"

  bash -c "$verify_cmd" >"$output_file" 2>&1
}

# --- GitHub result publishing ---------------------------------------------

github_pr_number=""
github_pr_url=""
github_pr_head_oid=""
github_pr_merge_state_status=""
github_pr_mergeable=""
github_owner=""
github_repo=""

load_github_pr_context() {
  local pr_view_cmd=(gh pr view)
  local pr_summary pr_path is_draft review_decision

  if ! command -v gh >/dev/null 2>&1; then
    echo "Warning: GitHub publishing requires gh CLI." >&2
    return 1
  fi

  if [[ -n "$pr_number" ]]; then
    pr_view_cmd+=("$pr_number")
  fi

  if ! pr_summary="$("${pr_view_cmd[@]}" \
    --json number,isDraft,reviewDecision,mergeStateStatus,mergeable,url,headRefOid \
    --jq "$(github_pr_state_jq)" 2>/dev/null)"; then
    echo "Warning: Unable to query GitHub PR context for BMAD result publishing." >&2
    return 1
  fi

  IFS=$'\037' read -r github_pr_number is_draft review_decision github_pr_merge_state_status github_pr_mergeable github_pr_url github_pr_head_oid <<< "$pr_summary"
  if [[ -z "$github_pr_number" || -z "$github_pr_url" || -z "$github_pr_head_oid" ]]; then
    echo "Warning: GitHub PR context is incomplete for BMAD result publishing." >&2
    return 1
  fi

  pr_path="${github_pr_url#*://}"
  pr_path="${pr_path#*/}"
  github_owner="${pr_path%%/*}"
  pr_path="${pr_path#*/}"
  github_repo="${pr_path%%/*}"
  if [[ -z "$github_owner" || -z "$github_repo" || "$github_owner" == "$github_pr_url" || "$github_repo" == "$github_pr_url" ]]; then
    echo "Warning: Unable to parse GitHub repository from PR URL: $github_pr_url" >&2
    return 1
  fi

  require_github_publish_context_matches_local_head
}

require_github_publish_context_matches_local_head() {
  local local_head_oid

  if [[ -z "$github_pr_head_oid" ]]; then
    echo "Warning: GitHub PR context is incomplete for BMAD result publishing." >&2
    return 1
  fi
  if ! local_head_oid="$(git rev-parse HEAD 2>/dev/null)"; then
    echo "Warning: Unable to resolve local HEAD for BMAD result publishing." >&2
    return 1
  fi
  if [[ "$local_head_oid" != "$github_pr_head_oid" ]]; then
    echo "Warning: Refusing to publish BMAD result because GitHub PR head $github_pr_head_oid does not match local HEAD $local_head_oid." >&2
    return 1
  fi

  return 0
}

post_github_commit_status() {
  local state="$1"
  local description="$2"
  local target_url api_path
  local status_args=()

  is_enabled "$post_github_status" || return 0
  load_github_pr_context || return 1

  target_url="${github_status_target_url:-$github_pr_url}"
  api_path="repos/${github_owner}/${github_repo}/statuses/${github_pr_head_oid}"
  status_args=(
    "$api_path"
    -X POST
    -f "state=$state"
    -f "context=$github_status_context"
    -f "description=$description"
  )
  if [[ -n "$target_url" ]]; then
    status_args+=(-f "target_url=$target_url")
  fi

  gh api "${status_args[@]}" >/dev/null
}

append_report_excerpt() {
  local title="$1"
  local file="$2"
  local line_count

  [[ -n "$file" && -f "$file" ]] || return 0

  line_count="$(wc -l < "$file" | tr -d '[:space:]')"
  {
    echo
    echo "<details>"
    echo "<summary>${title}</summary>"
    echo
    echo '```text'
    sed -n "1,${pr_comment_max_lines}p" "$file"
    if [[ "$line_count" =~ ^[0-9]+$ ]] && ((line_count > pr_comment_max_lines)); then
      echo
      echo "[truncated after ${pr_comment_max_lines} lines]"
    fi
    echo '```'
    echo "</details>"
  }
}

write_pr_comment_body() {
  local result="$1"
  local reason="$2"
  local review_file="${3:-}"
  local ci_file="${4:-}"
  local body_file="$5"
  local short_head

  short_head="$(git rev-parse --short HEAD 2>/dev/null || printf "unknown")"

  {
    echo "## ${review_result_label}: ${result}"
    echo
    echo "- Commit: \`${short_head}\`"
    echo "- Status context: \`${github_status_context}\`"
    echo "- Result: ${reason}"
    if [[ -n "$github_pr_url" ]]; then
      echo "- PR: ${github_pr_url}"
    fi
    append_report_excerpt "Review Output" "$review_file"
    append_report_excerpt "Verification Output" "$ci_file"
  } > "$body_file"
}

post_pr_result_comment() {
  local result="$1"
  local reason="$2"
  local review_file="${3:-}"
  local ci_file="${4:-}"
  local body_file

  is_enabled "$post_pr_comment" || return 0
  load_github_pr_context || return 1

  body_file="$(mktemp "${log_dir%/}/pr-comment-${result}.XXXXXX.md")"
  write_pr_comment_body "$result" "$reason" "$review_file" "$ci_file" "$body_file"
  gh pr comment "$github_pr_number" --body-file "$body_file" >/dev/null
}

publish_gate_result() {
  local result="$1"
  local reason="$2"
  local review_file="${3:-}"
  local ci_file="${4:-}"
  local state description
  local publish_ok=true

  case "$result" in
    PASS)
      state="success"
      description="${review_result_label} passed."
      ;;
    FAIL)
      state="failure"
      description="${review_result_label} failed."
      ;;
    PENDING)
      state="pending"
      description="${review_result_label} is running."
      ;;
    *)
      echo "Warning: Unknown BMAD result for publishing: $result" >&2
      return 1
      ;;
  esac

  if [[ "$result" == "PASS" ]]; then
    if { is_enabled "$post_github_status" || is_enabled "$post_pr_comment"; } \
      && ! require_clean_worktree_for_github_pass; then
      return 1
    fi
    if { is_enabled "$post_github_status" || is_enabled "$post_pr_comment"; } \
      && ! load_github_pr_context; then
      return 1
    fi
    if { is_enabled "$post_github_status" || is_enabled "$post_pr_comment"; } \
      && ! require_github_pr_mergeable_for_pass "$github_pr_merge_state_status" "$github_pr_mergeable" "BMAD result publishing"; then
      return 1
    fi
    if ! post_github_commit_status "$state" "$description"; then
      echo "Warning: Failed to publish GitHub status for BMAD result: $result" >&2
      publish_ok=false
    fi
    if [[ "$publish_ok" == "true" ]] && ! post_pr_result_comment "$result" "$reason" "$review_file" "$ci_file"; then
      echo "Warning: Failed to publish PR comment for BMAD result: $result" >&2
      post_github_commit_status "failure" "${review_result_label} result publishing failed." || true
      publish_ok=false
    fi
  else
    if ! post_github_commit_status "$state" "$description"; then
      echo "Warning: Failed to publish GitHub status for BMAD result: $result" >&2
      publish_ok=false
    fi
    if [[ "$result" != "PENDING" ]]; then
      if ! post_pr_result_comment "$result" "$reason" "$review_file" "$ci_file"; then
        echo "Warning: Failed to publish PR comment for BMAD result: $result" >&2
        publish_ok=false
      fi
    fi
  fi

  [[ "$publish_ok" == "true" ]]
}

publish_unexpected_failure_after_pending() {
  local exit_code=$?
  local failed_command="${BASH_COMMAND:-unknown command}"
  local failure_reason

  trap - ERR
  failure_reason="Unexpected AI review loop failure after pending publication (exit ${exit_code}): ${failed_command}"
  publish_gate_result "FAIL" "$failure_reason" "$latest_review_log" "$ci_log" || true
  echo "$failure_reason" >&2
  exit "$exit_code"
}

# --- Agent runners --------------------------------------------------------

run_review() {
  local agent="$1"
  local output_file="$2"
  local prompt

  case "$agent" in
    codex)
      prompt="$(build_review_prompt)"
      printf "%s" "$prompt" \
        | "${agent_env[@]}" "$codex_cmd" exec \
            ${codex_flags[@]+"${codex_flags[@]}"} \
            --sandbox "$review_sandbox" \
            --output-last-message "$output_file" - \
          >"${output_file}.log" 2>&1
      ;;
    claude)
      prompt="$(build_review_prompt)"
      local append_prompt
      if is_enabled "${AI_REVIEW_CLAUDE_USE_BUILTIN_REVIEW:-true}" \
        && [[ "$review_prompt_file" == "scripts/ai-review-prompts/review.md" ]] \
        && ! is_enabled "$require_gate_markers" \
        && [[ -z "$spec_path" ]]; then
        append_prompt=$(printf 'Apply the repository AI review policy below while using /review. After completing the review, output MUST follow this contract exactly: first line STATUS: PASS or STATUS: FAIL. If PASS, second line MUST be exactly: 0 issues. If FAIL, second line MUST be Issues: followed by a numbered list of concrete problems. Do not write anything before the status line.\n\n%s' "$prompt")
        "${agent_env[@]}" "$claude_cmd" -p "/review" \
          ${claude_flags[@]+"${claude_flags[@]}"} \
          --append-system-prompt "$append_prompt" \
          --output-format text \
          >"$output_file" 2>"${output_file}.log"
      else
        "${agent_env[@]}" "$claude_cmd" -p "$prompt" \
          ${claude_flags[@]+"${claude_flags[@]}"} \
          --append-system-prompt "After completing the review, your FIRST line of output MUST be exactly STATUS: PASS or STATUS: FAIL." \
          --output-format text \
          >"$output_file" 2>"${output_file}.log"
      fi
      ;;
  esac
}

run_fix() {
  local agent="$1"
  local output_file="$2"
  local review_log="$3"
  local ci_log="${4:-}"
  local prompt
  prompt="$(build_fix_prompt "$review_log" "$ci_log")"

  case "$agent" in
    codex)
      printf "%s" "$prompt" \
        | "${agent_env[@]}" "$codex_cmd" exec \
            ${codex_flags[@]+"${codex_flags[@]}"} \
            --sandbox "$fix_sandbox" \
            --output-last-message "$output_file" - \
          >"${output_file}.log" 2>&1
      ;;
    claude)
      "${agent_env[@]}" "$claude_cmd" -p "$prompt" \
        ${claude_flags[@]+"${claude_flags[@]}"} \
        --output-format text \
        >"$output_file" 2>"${output_file}.log"
      ;;
  esac
}

# --- Main loop ------------------------------------------------------------

iter=1
ci_log=""
last_verify_ok=true
latest_review_log=""

if is_enabled "$require_github_ci_corroboration" \
  && ! review_has_github_preflight_context; then
  failure_reason="GitHub preflight failed before AI review. Fix PR identity, check visibility, or local HEAD and rerun."
  echo "$failure_reason" >&2
  exit 1
fi

if ! publish_gate_result "PENDING" "BMAD FR/NFR review gate started." "" ""; then
  echo "Warning: Unable to publish pending BMAD gate status; continuing with local review." >&2
else
  trap publish_unexpected_failure_after_pending ERR
fi

while :; do
  if [[ "$max_iter" -ne 0 && "$iter" -gt "$max_iter" ]]; then
    failure_reason="Reached AI_REVIEW_MAX_ITER=$max_iter without PASS."
    publish_gate_result "FAIL" "$failure_reason" "$latest_review_log" "$ci_log" || true
    echo "$failure_reason" >&2
    exit 1
  fi

  all_pass=true
  fail_log=""
  remote_pending_found=false
  real_fail_found=false

  for agent in "${agents[@]}"; do
    ts=$(date +%Y%m%d_%H%M%S)
    review_log="$log_dir/review-${agent}-iter${iter}-${ts}.md"
    gate_failure_reason=""
    run_review "$agent" "$review_log"
    cp "$review_log" "$log_dir/review-latest-${agent}.md"
    latest_review_log="$review_log"

    status=$(parse_status_line "$review_log")
    if [[ "$status" == "UNKNOWN" ]]; then
      echo "Warning: Agent $agent did not produce STATUS line; treating as FAIL." >&2
      status="FAIL"
    fi

    if [[ "$status" == "PASS" ]]; then
      if ! review_pass_has_zero_issues_line "$review_log"; then
        gate_failure_reason="PASS output missing exact 0 issues line"
        status="FAIL"
      elif ! review_required_fixes_are_empty "$review_log"; then
        gate_failure_reason="PASS output has required fixes"
        status="FAIL"
      elif ! review_pass_has_empty_issues_section "$review_log"; then
        gate_failure_reason="PASS output has issues"
        status="FAIL"
      fi
    fi

    if [[ "$status" == "PASS" ]] && is_enabled "$require_gate_markers"; then
      if ! review_has_required_gate_markers "$review_log"; then
        gate_failure_reason="missing required gate markers"
        status="FAIL"
      elif is_enabled "$require_scorecard_validation" \
        && ! review_has_scorecard_evidence "$review_log"; then
        gate_failure_reason="missing or invalid scorecard evidence"
        status="FAIL"
      elif is_enabled "$require_github_ci_corroboration" \
        && ! review_has_github_ci_corroboration; then
        gate_failure_reason="GitHub corroboration failed"
        status="FAIL"
      fi
    fi

    if [[ "$status" == "FAIL" ]]; then
      all_pass=false
      if review_has_only_pending_remote_markers "$review_log"; then
        remote_pending_found=true
      else
        real_fail_found=true
      fi
      fail_log="${fail_log:-$log_dir/review-fail-iter${iter}-${ts}.md}"
      {
        echo "=== Agent: $agent ==="
        [[ -n "$gate_failure_reason" ]] && echo "Gate validation failure: $gate_failure_reason"
        cat "$review_log"
        echo
      } >> "$fail_log"
    fi
  done

  cp "${fail_log:-$log_dir/review-latest-${agents[-1]}.md}" \
    "$log_dir/review-latest.md" 2>/dev/null || true
  latest_review_log="$log_dir/review-latest.md"

  if [[ "$all_pass" == true ]]; then
    if is_enabled "$verify_on_pass"; then
      verify_ts=$(date +%Y%m%d_%H%M%S)
      ci_log="$log_dir/ci-pass-iter${iter}-${verify_ts}.log"
      if ! run_verify "$ci_log"; then
        failure_reason="Verification failed after AI review PASS (see $ci_log)."
        publish_gate_result "FAIL" "$failure_reason" "$latest_review_log" "$ci_log" || true
        echo "$failure_reason" >&2
        exit 1
      fi
      last_verify_ok=true
    fi
    if [[ "$last_verify_ok" != true ]]; then
      failure_reason="AI review PASS, but last verification failed. Fix verification failures first."
      publish_gate_result "FAIL" "$failure_reason" "$latest_review_log" "$ci_log" || true
      echo "$failure_reason" >&2
      exit 1
    fi
    if ! publish_gate_result "PASS" "AI review PASS." "$latest_review_log" "$ci_log"; then
      echo "AI review PASS, but publishing the BMAD gate result failed." >&2
      exit 1
    fi
    echo "AI review PASS." >&2
    exit 0
  fi

  if [[ "$remote_pending_found" == true && "$real_fail_found" != true ]]; then
    failure_reason="AI review is waiting for current-head remote CI/checks to complete."
    publish_gate_result "PENDING" "$failure_reason" "$latest_review_log" "$ci_log" || true
    echo "$failure_reason" >&2
    exit 1
  fi

  if ! post_github_commit_status "failure" "${review_result_label} failed."; then
    echo "Warning: Failed to publish GitHub status for BMAD review iteration failure." >&2
  fi

  # --- Fix phase ---
  fix_ts=$(date +%Y%m%d_%H%M%S)
  fix_log="$log_dir/fix-${fix_agent}-iter${iter}-${fix_ts}.md"
  run_fix "$fix_agent" "$fix_log" "$fail_log" "$ci_log"
  cp "$fix_log" "$log_dir/fix-latest.md"

  # --- Verify phase ---
  ci_log="$log_dir/ci-iter${iter}-${fix_ts}.log"
  if ! run_verify "$ci_log"; then
    echo "Warning: Verification failed (see $ci_log)." >&2
    last_verify_ok=false
  else
    last_verify_ok=true
  fi

  iter=$((iter + 1))
done
