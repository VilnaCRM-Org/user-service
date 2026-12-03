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
    private const BARE_SECRETS_CONTEXT = '/(?<![\w.\'"-])secrets(?![\w-])/i';
    private const WHOLE_CONTEXT = '/(?<![\w.\'"-])(?:%s)(?![\w-]|\s*[.\[])/i';
    private const SECRET_CONTEXTS = 'github|steps|needs';
    private const CONTEXT_REFERENCE = '/env\.%1$s\b|env\[\s*[\'"]%1$s[\'"]/';
    private const SHELL_REFERENCE = '/\$\{?%1$s\b/';

    public function __construct(
        private readonly WorkflowExpressionExtractor $expressions,
        private readonly WorkflowRegex $regex,
    ) {
    }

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
     * an expression is blanked before the secret expression and the `env` context references are
     * matched, so `${{ 'secrets.x' }}` and `${{ 'env.ALIAS' }}` are no reference. A bare
     * `secrets` context (`toJSON(secrets)`) counts as a secret, and so does a whole `github`,
     * `steps` or `needs` context (`toJSON(github)` holds `github.token`, `toJSON(steps)` holds
     * `outputs.token`) and a whole `env` context while an env alias holds a secret. A shell
     * variable is matched against the whole run block, since a literal such as `'$ALIAS'` is
     * rendered into it.
     *
     * @param list<string> $names
     */
    private function referencesSecret(string $text, array $names, bool $shell = false): bool
    {
        $expressions = $this->withoutLiterals(implode("\n", $this->expressions->bodies($text)));

        return $this->readsSecretContext($expressions, $names)
            || $this->referencesAny($expressions, $names, self::CONTEXT_REFERENCE)
            || ($shell && $this->referencesAny($text, $names, self::SHELL_REFERENCE));
    }

    /**
     * @param list<string> $names the env aliases that hold a secret
     */
    private function readsSecretContext(string $expressions, array $names): bool
    {
        return $this->regex->matches(self::SECRET_EXPRESSION, $expressions)
            || $this->regex->matches(self::BARE_SECRETS_CONTEXT, $expressions)
            || $this->readsWholeContext($expressions, $names);
    }

    /**
     * @param list<string> $names the env aliases that hold a secret
     */
    private function readsWholeContext(string $expressions, array $names): bool
    {
        $contexts = self::SECRET_CONTEXTS . ($names === [] ? '' : '|env');

        return $this->regex->matches(sprintf(self::WHOLE_CONTEXT, $contexts), $expressions);
    }

    /**
     * Replaces every string literal (`''` is the escaped quote) with `''`. A word-only literal
     * inside brackets stays, since it names the property of `secrets['NAME']` or
     * `github['token']`.
     */
    private function withoutLiterals(string $expressions): string
    {
        return $this->regex->replace(
            "/(\\[\\s*)'([\\w-]+)'|'(?:[^']|'')*'/",
            "$1'$2'",
            $expressions,
        );
    }

    /**
     * @param list<string> $names
     */
    private function referencesAny(string $text, array $names, string $format): bool
    {
        foreach ($names as $name) {
            if ($this->regex->matches(sprintf($format, preg_quote($name, '/')), $text)) {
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
