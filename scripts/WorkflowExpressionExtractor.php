<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Extracts the bodies of the `${{ }}` expressions of a workflow text (#478).
 */
final class WorkflowExpressionExtractor
{
    private const EXPRESSION = "/\\$\\{\\{((?:'(?:[^']|'')*'|[^'}]|\\}(?!\\}))*)\\}\\}/s";

    public function __construct(
        private readonly WorkflowRegex $regex,
    ) {
    }

    /**
     * A quoted string inside an expression is skipped whole, so a `}}` in it
     * (`format('}}', secrets.X)`) does not end the expression early.
     *
     * @return list<string>
     */
    public function bodies(string $text): array
    {
        return $this->regex->groups(self::EXPRESSION, $text)[1] ?? [];
    }

    /**
     * Replaces every string literal (`''` is the escaped quote) with `''`. A word-only literal
     * inside brackets stays, since it names the property of `secrets['NAME']` or
     * `github['token']`.
     */
    public function withoutLiterals(string $expressions): string
    {
        return $this->regex->replace(
            "/(\\[\\s*)'([\\w-]+)'|'(?:[^']|'')*'/",
            "$1'$2'",
            $expressions,
        );
    }
}
