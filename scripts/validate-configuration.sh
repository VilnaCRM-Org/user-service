#!/usr/bin/env bash

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# CONFIG_LOCKDOWN_ROOT lets a validator copy taken from the base branch validate another checkout.
PROJECT_ROOT="${CONFIG_LOCKDOWN_ROOT:-$(cd "$SCRIPT_DIR/.." && pwd)}"

ERROR_COUNT=0
WARNING_COUNT=0
ERRORS=""
WARNINGS=""

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m'

LOCKED_CONFIG_FILES=(
    "phpinsights.php"
    "phpinsights-tests.php"
    "psalm.xml"
    "deptrac.yaml"
    "infection.json5"
    "phpmd-strict.xml"
    "phpmd.tests.xml"
    ".php-cs-fixer.dist.php"
    "codecov.yml"
    "scripts/validate-configuration.sh"
    ".github/workflows/config-lockdown.yml"
    "scripts/config_invariants.py"
    "scripts/config_invariants_common.py"
    "scripts/config_invariants_quality.py"
    "scripts/config_invariants_compose.py"
    "scripts/config_invariants_dockerfile.py"
)

REQUIRED_DIRS=(
    "src"
    "src/Shared"
    "src/Shared/Application"
    "src/Shared/Domain"
    "src/Shared/Infrastructure"
    "config"
    "config/packages"
    "config/doctrine"
    "tests"
    "tests/Unit"
    "tests/Integration"
    "tests/Behat"
)

print_error() {
    echo -e "${RED}$1${NC}" >&2
}

print_success() {
    echo -e "${GREEN}$1${NC}"
}

print_warning() {
    echo -e "${YELLOW}$1${NC}"
}

print_info() {
    echo -e "${BLUE}$1${NC}"
}

add_error() {
    ERROR_COUNT=$((ERROR_COUNT + 1))
    ERRORS="${ERRORS}\n  - $1"
}

add_warning() {
    WARNING_COUNT=$((WARNING_COUNT + 1))
    WARNINGS="${WARNINGS}\n  - $1"
}

validate_directory_structure() {
    local validation_passed=true

    print_info "-> Validating required directory structure..."

    for dir in "${REQUIRED_DIRS[@]}"; do
        local dir_path="$PROJECT_ROOT/$dir"

        if [ ! -e "$dir_path" ]; then
            add_error "Missing required directory: $dir"
            validation_passed=false
        elif [ ! -d "$dir_path" ]; then
            add_error "Expected directory but found file: $dir"
            validation_passed=false
        fi
    done

    if [ "$validation_passed" = true ]; then
        print_success "  [OK] Directory structure validation passed"
    else
        print_error "  [FAIL] Directory structure validation failed"
    fi

    return $([ "$validation_passed" = true ] && echo 0 || echo 1)
}

get_all_config_files() {
    local files=()

    for file in "${LOCKED_CONFIG_FILES[@]}"; do
        files+=("$PROJECT_ROOT/$file")
    done

    printf '%s\n' "${files[@]}"
}

check_git_changes_to_config() {
    print_info "-> Checking for modifications to locked configuration files..."

    if ! git -C "$PROJECT_ROOT" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
        add_warning "Not a git repository - skipping git modification checks"
        return 0
    fi

    cd "$PROJECT_ROOT"

    local modified_files=()
    local comparison_successful=false
    local base_commit="HEAD"

    if git rev-parse --is-shallow-repository 2>/dev/null | grep -q "true"; then
        print_info "  -> Shallow clone detected; attempting to fetch base ref..."
        for ref in main master; do
            if git fetch --no-tags --depth=1 origin "$ref" >/dev/null 2>&1; then
                break
            fi
        done
    fi

    local candidate_refs=(origin/main origin/master main master)
    if [ -n "${BASE_REF:-}" ]; then
        candidate_refs=("$BASE_REF")
    fi

    for ref in "${candidate_refs[@]}"; do
        if git rev-parse --verify "$ref^{commit}" >/dev/null 2>&1; then
            local merge_base=""
            merge_base="$(git merge-base "$ref" HEAD 2>/dev/null || true)"

            if [ -n "$merge_base" ]; then
                base_commit="$merge_base"
                while IFS= read -r line; do
                    [ -n "$line" ] && modified_files+=("$PROJECT_ROOT/$line")
                done < <(git diff --no-renames --name-only "$merge_base" HEAD 2>/dev/null || true)
            else
                add_warning "Could not compute merge-base with $ref; falling back to $ref..HEAD diff"
                base_commit="$ref"
                while IFS= read -r line; do
                    [ -n "$line" ] && modified_files+=("$PROJECT_ROOT/$line")
                done < <(git diff --no-renames --name-only "$ref" HEAD 2>/dev/null || true)
            fi

            comparison_successful=true
            print_info "  -> Comparing against reference branch: $ref"
            break
        fi
    done

    while IFS= read -r line; do
        [ -n "$line" ] && modified_files+=("$PROJECT_ROOT/$line")
    done < <(git diff --no-renames --name-only HEAD 2>/dev/null || true)

    while IFS= read -r line; do
        [ -n "$line" ] && modified_files+=("$PROJECT_ROOT/$line")
    done < <(git diff --cached --name-only 2>/dev/null || true)

    if [ "$comparison_successful" = false ]; then
        if [ -n "${BASE_REF:-}" ]; then
            add_error "BASE_REF '$BASE_REF' does not resolve to a commit; cannot compare locked configuration files"
            return 1
        fi
        if [ "${CI:-}" = "true" ] || [ "${CI:-}" = "1" ]; then
            add_error "Could not find comparison reference branch; CI cannot validate locked config drift without base ref"
            return 1
        fi
        add_warning "No reference branch found; checked only local uncommitted/staged changes"
    fi

    local config_files=()
    while IFS= read -r line; do
        config_files+=("$line")
    done < <(get_all_config_files)

    local modified_config=()
    for modified_file in "${modified_files[@]}"; do
        for config_file in "${config_files[@]}"; do
            if [ "$modified_file" = "$config_file" ]; then
                # A locked file that does not exist at the comparison base is being
                # introduced, not modified; only existing locked files are protected.
                if git cat-file -e "$base_commit:${modified_file#$PROJECT_ROOT/}" 2>/dev/null; then
                    modified_config+=("$modified_file")
                fi
                break
            fi
        done
    done

    if [ ${#modified_config[@]} -gt 0 ]; then
        modified_config=($(printf '%s\n' "${modified_config[@]}" | sort -u))
    fi

    if [ ${#modified_config[@]} -gt 0 ] && [ "${CONFIG_CHANGE_APPROVED:-}" = "true" ]; then
        for file in "${modified_config[@]}"; do
            add_warning "Locked configuration file changed with approval (approved-config-change): ${file#$PROJECT_ROOT/}"
        done
        print_warning "  [APPROVED] ${#modified_config[@]} locked configuration file(s) changed with maintainer approval"
        return 0
    fi

    if [ ${#modified_config[@]} -gt 0 ]; then
        for file in "${modified_config[@]}"; do
            local rel_path="${file#$PROJECT_ROOT/}"
            add_error "Modification of locked configuration file is not allowed: $rel_path
      A maintainer must review the change and add the approved-config-change label to the pull request."
        done
        print_error "  [FAIL] Found ${#modified_config[@]} modified configuration file(s)"
        return 1
    fi

    print_success "  [OK] No modifications to locked configuration files detected"
    return 0
}

# Value-level invariants. They are checked on every run, including when the
# approved-config-change label is present: the label approves a reviewed
# configuration change, never a lowered threshold or a weakened security default.
forbid_pattern() {
    local rel_path="$1"
    local pattern="$2"
    local message="$3"
    local file_path="$PROJECT_ROOT/$rel_path"

    [ -f "$file_path" ] || return 0

    if grep -Eq -- "$pattern" "$file_path"; then
        add_error "Invariant violated in $rel_path: $message"
        INVARIANTS_OK=false
    fi
}

# Structured files (JSON5, YAML, dotenv, Dockerfile) are checked by a parser, never by grep.
validate_structured_invariants() {
    local output status=0
    output="$(python3 "$SCRIPT_DIR/config_invariants.py" "$PROJECT_ROOT" 2>&1)" || status=$?
    if [ "$status" -ne 0 ]; then
        INVARIANTS_OK=false
        if [ -z "$output" ]; then
            output="config_invariants.py failed with exit code $status"
        fi
        while IFS= read -r line; do
            add_error "Invariant violated in $line"
        done <<< "$output"
    fi
}

# Reads the effective phpinsights requirements by evaluating the config with php, so comments
# and computed keys cannot fool the check. Fails closed when php is missing.
validate_phpinsights_thresholds() {
    local insights_file min_complexity
    if ! command -v php >/dev/null 2>&1; then
        add_error "php is required to validate phpinsights thresholds"
        INVARIANTS_OK=false
        return
    fi

    for insights_file in phpinsights.php phpinsights-tests.php; do
        min_complexity=94
        [ "$insights_file" = "phpinsights-tests.php" ] && min_complexity=95

        if [ ! -f "$PROJECT_ROOT/$insights_file" ]; then
            add_error "Missing file required for invariant check: $insights_file (phpinsights thresholds)"
            INVARIANTS_OK=false
            continue
        fi

        local failures
        failures="$(php -r '
            $config = require $argv[1];
            $requirements = is_array($config) ? ($config["requirements"] ?? null) : null;
            $minimums = ["min-quality" => 100, "min-complexity" => (int) $argv[2], "min-architecture" => 100, "min-style" => 100];
            foreach ($minimums as $key => $minimum) {
                $value = is_array($requirements) ? ($requirements[$key] ?? null) : null;
                if (!is_int($value) && !is_float($value)) {
                    echo "$key must be defined as a number\n";
                } elseif ($value < $minimum) {
                    echo "$key must not be lowered (minimum $minimum, found $value)\n";
                }
            }
        ' "$PROJECT_ROOT/$insights_file" "$min_complexity" 2>&1)" || failures="${failures:-the file could not be evaluated}"

        if [ -n "$failures" ]; then
            while IFS= read -r line; do
                add_error "Invariant violated in $insights_file: $line"
            done <<< "$failures"
            INVARIANTS_OK=false
        fi
    done
}

validate_value_invariants() {
    INVARIANTS_OK=true

    print_info "-> Validating protected thresholds and production security defaults..."

    local msi_override='--min-(covered-)?msi'
    local msi_message="infection thresholds live only in infection.json5; do not override them on the command line"

    forbid_pattern "Makefile" "$msi_override" "$msi_message"

    local workflow
    for workflow in "$PROJECT_ROOT"/.github/workflows/*.yml "$PROJECT_ROOT"/.github/workflows/*.yaml; do
        [ -f "$workflow" ] || continue
        forbid_pattern "${workflow#"$PROJECT_ROOT"/}" "$msi_override" "$msi_message"
    done

    validate_phpinsights_thresholds

    validate_structured_invariants

    if [ "$INVARIANTS_OK" = true ]; then
        print_success "  [OK] Protected thresholds and production security defaults hold"
        return 0
    fi

    print_error "  [FAIL] A protected threshold or production security default was weakened"
    return 1
}

report_results() {
    echo ""
    echo "========================================"
    echo "Validation Results"
    echo "========================================"

    if [ $ERROR_COUNT -eq 0 ] && [ $WARNING_COUNT -eq 0 ]; then
        print_success "[OK] Configuration validation passed"
        return 0
    fi

    if [ $ERROR_COUNT -gt 0 ]; then
        echo ""
        print_error "[FAIL] Configuration validation failed"
        echo ""
        echo "Errors:"
        echo -e "$ERRORS"
    fi

    if [ $WARNING_COUNT -gt 0 ]; then
        echo ""
        print_warning "Warnings:"
        echo -e "$WARNINGS"
    fi

    echo ""
    echo "========================================"
    if [ $ERROR_COUNT -gt 0 ]; then
        print_error "Found $ERROR_COUNT error(s)"
        if [ $WARNING_COUNT -gt 0 ]; then
            print_warning "Found $WARNING_COUNT warning(s)"
        fi
        echo ""
        print_error "Please keep required directories present and locked config files unchanged."
        return 1
    fi

    return 0
}

main() {
    print_info "========================================"
    print_info "Configuration Validation"
    print_info "========================================"
    print_info "Project root: $PROJECT_ROOT"
    echo ""

    local validation_passed=true

    if ! validate_directory_structure; then
        validation_passed=false
    fi

    if ! check_git_changes_to_config; then
        validation_passed=false
    fi

    if ! validate_value_invariants; then
        validation_passed=false
    fi

    echo ""

    if ! report_results; then
        exit 1
    fi

    if [ "$validation_passed" = false ]; then
        exit 1
    fi

    exit 0
}

main "$@"
