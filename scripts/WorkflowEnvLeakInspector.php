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
        $jobAliases = [...$this->aliases($workflowEnv), ...$this->aliases($job['env'] ?? null)];
        $steps = $job['steps'] ?? [];
        foreach (is_array($steps) ? $steps : [] as $step) {
            if (!is_array($step)) {
                continue;
            }
            $names = [...$jobAliases, ...$this->aliases($step['env'] ?? null)];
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
            && $this->referencesSecret($run, $names);
    }

    /**
     * @param list<string> $names
     */
    private function referencesSecret(string $text, array $names): bool
    {
        if (preg_match(self::SECRET_EXPRESSION, $text) === 1) {
            return true;
        }
        foreach ($names as $name) {
            $quoted = preg_quote($name, '/');
            if (preg_match(sprintf('/\$\{?%s\b|env\.%s\b/', $quoted, $quoted), $text) === 1) {
                return true;
            }
        }

        return false;
    }

    /**
     * Names of the env variables whose value is a secret expression.
     *
     * @return list<string>
     */
    private function aliases(array|string|int|float|bool|null $env): array
    {
        $names = [];
        foreach (is_array($env) ? $env : [] as $name => $value) {
            if (is_string($value) && preg_match(self::SECRET_EXPRESSION, $value) === 1) {
                $names[] = (string) $name;
            }
        }

        return $names;
    }
}
