<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Reports the credential-isolation problems of one job of a pull_request workflow (#478).
 */
final class WorkflowJobInspector
{
    /**
     * Write-capable credentials. A job that references one of them is privileged.
     * CODECOV_TOKEN is deliberately absent: it can only upload coverage reports to Codecov
     * and cannot write to the repository, so jobs that run tests with it stay unprivileged.
     */
    private const PRIVILEGED_SECRETS = [
        'VILNACRM_APP_PRIVATE_KEY',
        'VILNACRM_APP_ID',
        'GPG_PRIVATE_KEY',
        'GPG_PASSPHRASE',
    ];
    private const TOKEN_ACTIONS = ['actions/create-github-app-token', 'tibdex/github-app-token'];
    private const UNTRUSTED_USES = ['super-linter', 'setup-node', 'shivammathur/setup-php'];
    private const UNTRUSTED_COMMANDS = ['make', 'composer', 'npm', 'npx', 'yarn', 'docker', 'php'];
    private const UNTRUSTED_PATHS = ['bin/console', './scripts'];
    private const SECRET_WORDS = '/secrets\.|PASSPHRASE|TOKEN|SECRET|PASSWORD|PRIVATE_KEY/i';

    /**
     * @param array<array-key, mixed> $job
     *
     * @return list<string>
     */
    public function problems(array $job): array
    {
        $privileged = $this->isPrivileged($job);
        $problems = [];
        foreach ($this->steps($job) as $step) {
            $problems = [...$problems, ...$this->stepProblems($step, $privileged)];
        }

        return array_values(array_unique($problems));
    }

    /**
     * @param array<array-key, mixed> $step
     *
     * @return list<string>
     */
    private function stepProblems(array $step, bool $privileged): array
    {
        $problems = [];
        if ($this->checkoutKeepsCredentials($step)) {
            $problems[] = 'actions/checkout without persist-credentials: false';
        }
        if ($privileged && $this->runsUntrustedCode($step)) {
            $problems[] = 'privileged job runs untrusted code: ' . $this->describe($step);
        }
        if ($privileged && $this->writesSecretToEnv($step)) {
            $problems[] = 'privileged job writes a secret to $GITHUB_ENV';
        }

        return $problems;
    }

    /**
     * @param array<array-key, mixed> $job
     */
    private function isPrivileged(array $job): bool
    {
        foreach ($this->steps($job) as $step) {
            if ($this->usesAny($step, self::TOKEN_ACTIONS)) {
                return true;
            }
        }
        $pattern = sprintf('/secrets\.(%s)\b/', implode('|', self::PRIVILEGED_SECRETS));

        return preg_match($pattern, var_export($job, true)) === 1;
    }

    /**
     * @param array<array-key, mixed> $step
     */
    private function runsUntrustedCode(array $step): bool
    {
        if ($this->usesAny($step, self::UNTRUSTED_USES)) {
            return true;
        }

        return $this->runsUntrustedCommand($this->run($step));
    }

    private function runsUntrustedCommand(string $run): bool
    {
        $commands = implode('|', self::UNTRUSTED_COMMANDS);
        if (preg_match(sprintf('/(?:^|[\s;&|(`])(?:%s)\b/m', $commands), $run) === 1) {
            return true;
        }
        foreach (self::UNTRUSTED_PATHS as $path) {
            if (str_contains($run, $path)) {
                return true;
            }
        }

        return false;
    }

    /**
     * @param array<array-key, mixed> $step
     */
    private function writesSecretToEnv(array $step): bool
    {
        foreach (explode("\n", $this->run($step)) as $line) {
            if (str_contains($line, 'GITHUB_ENV') && preg_match(self::SECRET_WORDS, $line) === 1) {
                return true;
            }
        }

        return false;
    }

    /**
     * @param array<array-key, mixed> $step
     */
    private function checkoutKeepsCredentials(array $step): bool
    {
        if (!$this->usesAny($step, ['actions/checkout'])) {
            return false;
        }
        $with = $step['with'] ?? [];
        $value = is_array($with) ? ($with['persist-credentials'] ?? true) : true;

        return $value !== false && $value !== 'false';
    }

    /**
     * @param array<array-key, mixed> $step
     * @param list<string> $needles
     */
    private function usesAny(array $step, array $needles): bool
    {
        foreach ($needles as $needle) {
            if (str_contains($this->uses($step), $needle)) {
                return true;
            }
        }

        return false;
    }

    /**
     * @param array<array-key, mixed> $step
     */
    private function describe(array $step): string
    {
        $uses = $this->uses($step);

        return $uses === '' ? 'run step' : $uses;
    }

    /**
     * @param array<array-key, mixed> $step
     */
    private function uses(array $step): string
    {
        $uses = $step['uses'] ?? '';

        return is_string($uses) ? $uses : '';
    }

    /**
     * @param array<array-key, mixed> $step
     */
    private function run(array $step): string
    {
        $run = $step['run'] ?? '';

        return is_string($run) ? $run : '';
    }

    /**
     * @param array<array-key, mixed> $job
     *
     * @return list<array<array-key, mixed>>
     */
    private function steps(array $job): array
    {
        $steps = $job['steps'] ?? [];

        return array_values(array_filter(is_array($steps) ? $steps : [], 'is_array'));
    }
}
