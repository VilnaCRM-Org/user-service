#!/bin/sh
# Lints the GO Feature Flag files under deploy/flags/ (see flags-lint.py for the rules).
# Usage: flags-lint.sh [--root DIR] [file ...]   Exit status: 0 clean, 1 violations, 2 usage error.
set -eu
exec python3 "$(dirname "$0")/flags-lint.py" "$@"
