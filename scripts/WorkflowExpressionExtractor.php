<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Extracts the bodies of the `${{ }}` expressions of a workflow text (#478).
 */
final class WorkflowExpressionExtractor
{
    private const EXPRESSION = "/\\$\\{\\{((?:'(?:[^']|'')*'|[^'}]|\\}(?!\\}))*)\\}\\}/s";

    /**
     * A quoted string inside an expression is skipped whole, so a `}}` in it
     * (`format('}}', secrets.X)`) does not end the expression early.
     *
     * @return list<string>
     */
    public function bodies(string $text): array
    {
        preg_match_all(self::EXPRESSION, $text, $matches);

        return $matches[1];
    }
}
