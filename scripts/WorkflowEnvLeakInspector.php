<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Detects run blocks that write a secret to $GITHUB_ENV, directly or through an env alias (#478).
 */
final class WorkflowEnvLeakInspector
{
    private const SECRET_EXPRESSION
        = '/secrets\s*[.\[]|(?:github|outputs)\s*(?:\.\s*|\[\s*[\'"])token\b/i';

    /**
     * @param array<array-key, array|scalar|null> $job
     */
    public function leaks(array|string|int|float|bool|null $workflowEnv, array $job): bool
    {
        $aliases = $this->scope($this->scope([], $workflowEnv), $job['env'] ?? null);
        $steps = $job['steps'] ?? [];
        foreach (is_array($steps) ? $steps : [] as $step) {
            if (!is_array($step)) {
                continue;
            }
            $names = array_keys(array_filter($this->scope($aliases, $step['env'] ?? null)));
            if ($this->runLeaks($step['run'] ?? null, $names)) {
                return true;
            }
        }

        return false;
    }

    /**
     * The whole run block is inspected, so heredocs and `{ ...; } >> "$GITHUB_ENV"` groups
     * cannot hide a secret on another line.
     *
     * @param list<string> $names
     */
    private function runLeaks(array|string|int|float|bool|null $run, array $names): bool
    {
        return is_string($run)
            && str_contains($run, 'GITHUB_ENV')
            && $this->referencesSecret($run, $names, true);
    }

    /**
     * A run block expands shell variables (`$A`, `${A}`). An env value does not: GitHub passes
     * `$A` through literally, so only the `${{ }}` expressions are scanned, and a literal value
     * such as `secrets.example` is no secret. A secret expression counts only inside `${{ }}`
     * in both kinds of text, so a run line such as `echo STATUS=docs.secrets.example` is no leak;
     * the shell variable aliases are matched against the whole run block. A string literal inside
     * an expression is blanked before the secret expression is matched, so `${{ 'secrets.x' }}`
     * is no reference; the aliases are matched against the unblanked expressions.
     *
     * @param list<string> $names
     */
    private function referencesSecret(string $text, array $names, bool $shell = false): bool
    {
        $expressions = $this->expressions($text);

        return preg_match(self::SECRET_EXPRESSION, $this->withoutLiterals($expressions)) === 1
            || $this->referencesAny($shell ? $text : $expressions, $names, $shell);
    }

    /**
     * The bodies of the `${{ }}` expressions. A quoted string inside an expression is skipped
     * whole, so a `}}` in it (`format('}}', secrets.X)`) does not end the expression early.
     */
    private function expressions(string $text): string
    {
        preg_match_all("/\\$\\{\\{((?:'(?:[^']|'')*'|[^'}]|\\}(?!\\}))*)\\}\\}/s", $text, $matches);

        return implode("\n", $matches[1]);
    }

    /**
     * Replaces every string literal (`''` is the escaped quote) with `''`. A word-only literal
     * inside brackets stays, since it names the property of `secrets['NAME']` or
     * `github['token']`.
     */
    private function withoutLiterals(string $expressions): string
    {
        return (string) preg_replace(
            "/(\\[\\s*)'([\\w-]+)'|'(?:[^']|'')*'/",
            "$1'$2'",
            $expressions,
        );
    }

    /**
     * @param list<string> $names
     */
    private function referencesAny(string $text, array $names, bool $shell): bool
    {
        $variable = $shell ? '\$\{?%1$s\b|' : '';
        foreach ($names as $name) {
            $quoted = preg_quote($name, '/');
            $pattern = sprintf(
                '/%2$senv\.%1$s\b|env\[\s*[\'"]%1$s[\'"]/',
                $quoted,
                sprintf($variable, $quoted),
            );
            if (preg_match($pattern, $text) === 1) {
                return true;
            }
        }

        return false;
    }

    /**
     * Adds the variables of one env scope to the aliases it inherits. A value is a secret when
     * it is a secret expression or references an alias, which is resolved until nothing
     * changes. A variable with a non-secret value overrides an alias of the same name.
     *
     * @param array<string, bool> $inherited
     * @param array<array-key, array|scalar|null>|scalar|null $env
     *
     * @return array<string, bool>
     */
    private function scope(array $inherited, array|string|int|float|bool|null $env): array
    {
        $known = array_keys(array_filter($inherited));
        $scoped = [];
        do {
            $changed = false;
            foreach (is_array($env) ? $env : [] as $name => $value) {
                if (!($scoped[(string) $name] ?? false) && $this->isSecretValue($value, $known)) {
                    $scoped[(string) $name] = true;
                    $known[] = (string) $name;
                    $changed = true;
                }
            }
        } while ($changed);
        foreach (is_array($env) ? array_keys($env) : [] as $name) {
            $inherited[(string) $name] = $scoped[(string) $name] ?? false;
        }

        return $inherited;
    }

    /**
     * @param list<string> $known
     */
    private function isSecretValue(array|string|int|float|bool|null $value, array $known): bool
    {
        return is_string($value) && $this->referencesSecret($value, $known);
    }
}
