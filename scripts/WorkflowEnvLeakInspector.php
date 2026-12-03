<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Detects steps that write a secret to $GITHUB_ENV, directly or through an env alias (#478).
 */
final class WorkflowEnvLeakInspector
{
    private const SECRET_EXPRESSION = '/secrets\s*[.\[]|github\.token|outputs\.token/';

    /**
     * @param array<array-key, mixed> $job
     */
    public function leaks(mixed $workflowEnv, array $job): bool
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
     * @param list<string> $names
     */
    private function runLeaks(mixed $run, array $names): bool
    {
        if (!is_string($run)) {
            return false;
        }
        foreach (explode("\n", $run) as $line) {
            if (str_contains($line, 'GITHUB_ENV') && $this->referencesSecret($line, $names)) {
                return true;
            }
        }

        return false;
    }

    /**
     * @param list<string> $names
     */
    private function referencesSecret(string $line, array $names): bool
    {
        if (preg_match(self::SECRET_EXPRESSION, $line) === 1) {
            return true;
        }
        foreach ($names as $name) {
            $quoted = preg_quote($name, '/');
            if (preg_match(sprintf('/\$\{?%s\b|env\.%s\b/', $quoted, $quoted), $line) === 1) {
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
    private function aliases(mixed $env): array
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
